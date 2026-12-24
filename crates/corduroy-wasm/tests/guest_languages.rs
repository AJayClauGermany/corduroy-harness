//! Add-ons written in JavaScript and Python with the SDKs in `sdk/`, loaded by the add-on host like
//! any other. Built by `scripts/guests.sh` from `examples/`; each test skips when its add-on
//! is not built, unless `CORDUROY_REQUIRE_GUESTS` is set (CI sets it).
//!
//! Both languages implement the same `notes` add-on, so the same checks run against each:
//! tools work, a tool's error reaches the add-on host as the right kind, notes are kept in `state`,
//! and the SDK routes `console.log`/`print`, the clock and the random source to host calls.
//!
//! Both SDKs also let a tool return content blocks, images included, and hand an add-on the
//! blocks of a tool it calls. JavaScript is checked through the script host and Python
//! through the SDK's own test add-on (`sdk/python/tests/blocks.py`).

use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use corduroy_backends::{HTTP, HttpClients, KERNELS, Kernels, SECRETS, Secrets};
use corduroy_core::{
    App, Content, Draft, EventStream, FiberState, GATES, Gates, Keep, MODELS, Models, PROMPTS,
    Prompts, Query, SERVICES, Scope, Services, Source, TOOLS, ToolError, ToolOutput, ToolSpec,
    Tools, tool_fn,
};
use corduroy_test_support::{compile_cache, guest, scratch};
use corduroy_wasm::{CAPABILITIES, WasmAddOn, WasmRuntime};
use serde_json::{Value, json};

struct Host {
    app: App,
    tools: Arc<Tools>,
    prompts: Arc<Prompts>,
}

fn host(events: Arc<EventStream>) -> Result<Host, Box<dyn Error>> {
    let tools = Arc::new(Tools::new());
    let prompts = Arc::new(Prompts::new());
    let mut app = App::with_events(events);
    app.provide(TOOLS, Arc::clone(&tools))?;
    app.provide(PROMPTS, Arc::clone(&prompts))?;
    app.provide(GATES, Arc::new(Gates::new()))?;
    app.provide(SERVICES, Arc::new(Services::new()))?;
    app.provide(KERNELS, Arc::new(Kernels::new()))?;
    app.provide(MODELS, Arc::new(Models::new()))?;
    app.provide(SECRETS, Arc::new(Secrets::new()))?;
    app.provide(HTTP, Arc::new(HttpClients::new()))?;
    Ok(Host {
        app,
        tools,
        prompts,
    })
}

/// The notes add-on built from `component`, with the capabilities it was built with.
fn notes(dir: &Path, component: &Path) -> Result<WasmAddOn, Box<dyn Error>> {
    Ok(WasmRuntime::cached(compile_cache())?
        .with_root(dir)
        .load(component)?
        .named("notes")
        .grant("state", Scope::any())
        .grant("log", Scope::any())
        .grant("clock", Scope::any())
        .grant("random", Scope::any()))
}

fn call(host: &Host, tool: &str, input: &Value) -> Result<String, ToolError> {
    host.tools
        .call(tool, &input.to_string())
        .map(|output| output.to_text())
}

/// The current year, near enough.
fn this_year() -> u64 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    1970 + seconds / 31_556_952
}

/// What `note_list` returns, parsed.
fn listed(host: &Host) -> Result<Vec<Value>, Box<dyn Error>> {
    Ok(serde_json::from_str(&call(
        host,
        "notes__note_list",
        &json!({}),
    )?)?)
}

/// A test that the notes add-on built as `$guest` passes the checks every language must: its tools
/// and their flags, errors of the right kind, the add-on host's randomness and time, its log lines
/// on the stream, and notes kept in `state` across a reload.
macro_rules! notes_add_on_works {
    ($test:ident, $guest:literal) => {
        #[test]
        fn $test() {
            let Some(component) = guest($guest) else {
                return;
            };
            let dir = scratch($guest);
            let events = Arc::new(EventStream::new());
            let mut host = host(Arc::clone(&events)).unwrap();
            let id = host.app.plugin(notes(&dir, &component).unwrap());
            assert_eq!(host.app.state(id), Some(&FiberState::Active));

            // The tools, with the flags each declared.
            let flags: Vec<(String, bool, bool)> = host
                .tools
                .specs()
                .into_iter()
                .map(|spec| (spec.name, spec.read_only, spec.replay_safe))
                .collect();
            assert_eq!(
                flags,
                [
                    ("notes__note_add".to_owned(), false, false),
                    ("notes__note_list".to_owned(), true, true),
                    ("notes__note_remove".to_owned(), false, false)
                ]
            );
            // And what the list said of the size of its results, by name.
            let listing = host.tools.get("notes__note_list").unwrap().spec().result.unwrap();
            assert_eq!((listing.tokens, listing.keep), (4096, Keep::Head));
            assert!(host.prompts.render().is_empty(), "no notes, no prompt part");

            // Ids come from the add-on host's random source, so two differ; times from its clock.
            let first = call(&host, "notes__note_add", &json!({"text": "buy milk"})).unwrap();
            let second = call(&host, "notes__note_add", &json!({"text": "call home"})).unwrap();
            assert_eq!(first.len(), 8);
            assert_ne!(first, second);
            let saved = listed(&host).unwrap();
            assert_eq!(saved.len(), 2);
            let at = saved[0]["at"].as_str().unwrap();
            let year: u64 = at.get(..4).unwrap().parse().unwrap();
            assert!(year.abs_diff(this_year()) <= 1, "the clock said {at}");

            // A tool's own error and bad input come back as the right kinds.
            assert!(matches!(
                call(&host, "notes__note_add", &json!({"text": ""})),
                Err(ToolError::InvalidInput(_))
            ));
            assert!(matches!(
                host.tools.call("notes__note_add", "not json"),
                Err(ToolError::InvalidInput(_))
            ));
            assert!(matches!(
                call(&host, "notes__note_remove", &json!({"id": "nope"})),
                Err(ToolError::InvalidInput(_))
            ));
            let removed = call(&host, "notes__note_remove", &json!({"id": first})).unwrap();
            assert_eq!(removed, format!("removed {first}"));

            // The prompt part counts what is left, and the add-on's own log line was recorded.
            let rendered = host.prompts.render();
            assert!(rendered[0].1.contains("1 saved note"), "{rendered:?}");
            let logs = events.read(&Query::all().topics("plugin/log")).unwrap();
            assert!(
                logs.iter().any(|event| event.payload.contains("saved note")),
                "{logs:?}"
            );

            // Notes are in `state`, so the add-on loaded again finds them.
            host.app.dispose(id).unwrap();
            let again = host.app.plugin(notes(&dir, &component).unwrap());
            assert_eq!(host.app.state(again), Some(&FiberState::Active));
            assert_eq!(listed(&host).unwrap()[0]["id"], json!(second));
        }
    };
}

notes_add_on_works!(
    a_javascript_add_on_built_with_the_sdk_works_in_the_host,
    "notes_js"
);
notes_add_on_works!(
    a_python_add_on_built_with_the_sdk_works_in_the_host,
    "notes_py"
);

/// A test that the notes add-on built as `$guest` imports the capabilities it was built with
/// and nothing more: an add-on is instantiated only with every capability its world imports,
/// and the world is what the SDK generated from the capability list. One test for each
/// language, so that none compiles two engines.
macro_rules! imports_only_what_it_was_built_with {
    ($test:ident, $guest:literal) => {
        #[test]
        fn $test() {
            let Some(component) = guest($guest) else {
                return;
            };
            let add_on = WasmRuntime::cached(compile_cache())
                .unwrap()
                .load(component)
                .unwrap();
            assert_eq!(add_on.requires(), ["log", "clock", "random", "state"]);
        }
    };
}

imports_only_what_it_was_built_with!(
    a_javascript_add_on_imports_only_the_capabilities_it_was_built_with,
    "notes_js"
);
imports_only_what_it_was_built_with!(
    a_python_add_on_imports_only_the_capabilities_it_was_built_with,
    "notes_py"
);

/// The script host as the automation `name` running `script`, linked to every capability
/// with an empty scope except those in `grants`.
fn automation(
    dir: &Path,
    name: &str,
    script: &str,
    grants: &[(&str, Scope)],
) -> Result<Option<WasmAddOn>, Box<dyn Error>> {
    let Some(component) = guest("script_host_js") else {
        return Ok(None);
    };
    let mut add_on = WasmRuntime::cached(compile_cache())?
        .with_root(dir)
        .load(component)?
        .named(name)
        .config(json!({"name": name, "script": script}).to_string());
    for &capability in CAPABILITIES {
        add_on = add_on.grant(capability, Scope::none());
    }
    for (capability, scope) in grants {
        add_on = add_on.grant(*capability, scope.clone());
    }
    Ok(Some(add_on))
}

const SAVE: &str = r"
return {
  tools: {
    save: {
      description: 'Write a file',
      run({ path, text }) { host.fsWrite.write(path, text); return 'saved'; },
    },
  },
};";

/// One script-host component runs any number of automations, each with its own script and
/// its own grants, and nothing is compiled per automation.
#[test]
fn the_script_host_runs_automations_each_within_its_own_grants() {
    let dir = scratch("script-host");
    let mut host = host(Arc::new(EventStream::new())).unwrap();
    let allowed = [("fs-write", Scope::subtree(&dir.to_string_lossy()))];
    let Some(writer) = automation(&dir, "writer", SAVE, &allowed).unwrap() else {
        return;
    };
    let unwritten = SAVE.replace("save:", "keep:");
    let reader = automation(&dir, "reader", &unwritten, &[])
        .unwrap()
        .unwrap();
    let writer = host.app.plugin(writer);
    let reader = host.app.plugin(reader);
    assert_eq!(host.app.state(writer), Some(&FiberState::Active));
    assert_eq!(host.app.state(reader), Some(&FiberState::Active));

    let path = dir.join("out.txt").to_string_lossy().into_owned();
    let input = json!({"path": path, "text": "hi"});
    assert_eq!(call(&host, "writer__save", &input).unwrap(), "saved");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
    // The same script, granted nothing: the add-on host refuses the write.
    assert!(matches!(
        call(&host, "reader__keep", &input),
        Err(ToolError::Denied(_))
    ));
}

/// A host call's failure other than a refusal reaches a script as the case the add-on host
/// gave it (here `not-found`), and a tool that lets it through fails with the host's words.
#[test]
fn a_host_error_reaches_a_script_as_its_case() {
    let dir = scratch("script-host-errors");
    let mut host = host(Arc::new(EventStream::new())).unwrap();
    let script = r"
return {
  tools: {
    peek: {
      description: 'Read a file, saying how a failure came back',
      run({ path }) {
        try { return host.fsRead.read(path); } catch (error) { return error.payload.tag; }
      },
    },
    look: { description: 'Read a file', run({ path }) { return host.fsRead.read(path); } },
  },
};";
    let grants = [("fs-read", Scope::subtree(&dir.to_string_lossy()))];
    let Some(reader) = automation(&dir, "reader", script, &grants).unwrap() else {
        return;
    };
    host.app.plugin(reader);
    let missing = dir.join("missing.txt").to_string_lossy().into_owned();
    let input = json!({ "path": missing });

    assert_eq!(call(&host, "reader__peek", &input).unwrap(), "not-found");
    let Err(ToolError::Failed(said)) = call(&host, "reader__look", &input) else {
        panic!("a missing file is a failure of the tool");
    };
    assert!(said.contains("missing.txt"), "{said}");
}

/// A script learns what its tools go by through `names`, which it is granted nothing for.
#[test]
fn a_script_learns_what_its_tools_go_by() {
    let dir = scratch("script-host-names");
    let mut host = host(Arc::new(EventStream::new())).unwrap();
    let script = r"
return {
  tools: {
    me: { description: 'Say what this tool and its sibling go by', run() {
      return `${host.names.tool('me')} ${host.names.tool('sib')}`;
    } },
    sib: { description: 'Nothing', run() { return ''; } },
  },
};";
    let Some(namer) = automation(&dir, "namer", script, &[]).unwrap() else {
        return;
    };
    host.app.plugin(namer.bare([("me", "who")]));
    assert_eq!(call(&host, "who", &json!({})).unwrap(), "who namer__sib");
}

/// An automation's trigger is an event subscription and its action a host call: here it
/// answers every `ping` with a `pong`, with no model involved.
#[test]
fn a_scripted_automation_reacts_to_events() {
    let dir = scratch("script-host-events");
    let events = Arc::new(EventStream::new());
    let mut host = host(Arc::clone(&events)).unwrap();
    let script = r"
return {
  subscriptions: ['ping'],
  onEvent(event) { host.events.emit('pong', event.payload); },
};";
    let grants = [("events", Scope::none().allow("pong"))];
    let Some(echo) = automation(&dir, "echo", script, &grants).unwrap() else {
        return;
    };
    host.app.plugin(echo);
    events
        .emit(Draft::new(Source::User, "ping").payload(r#"{"n":1}"#))
        .unwrap();
    let pongs = events.read(&Query::all().topics("pong")).unwrap();
    assert_eq!(pongs.len(), 1);
    assert_eq!(pongs[0].payload, r#"{"n":1}"#);
    assert_eq!(pongs[0].source.to_string(), "plugin:echo");
}

/// The eight bytes every PNG file starts with. Not text, and not valid UTF-8.
const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// Register the native tool `snap`, which returns a caption and an image.
fn snap(host: &Host) -> Result<(), Box<dyn Error>> {
    let spec = ToolSpec::new("snap", "", r#"{"type":"object"}"#).read_only(true);
    let snap = tool_fn(spec, |_| {
        Ok(vec![
            Content::text("the view"),
            Content::image("image/png", PNG),
        ])
    });
    host.tools.insert("snap", Arc::new(snap))?;
    Ok(())
}

/// What the content tools of an add-on return, in every SDK: `picture`, given bytes of every
/// value, a caption and those bytes as an image; `image` one image on its own; `numbers` a
/// list that is not blocks; and `relay` the text of what `snap` returned followed by its
/// blocks. `numbers` is JSON, read and written again here so that a language's spacing does
/// not matter.
fn content_tools(host: &Host) -> Result<[ToolOutput; 4], Box<dyn Error>> {
    let every_byte: Vec<u8> = (0..=u8::MAX).collect();
    let picture = json!({"bytes": every_byte}).to_string();
    let picture = host.tools.call("blocks__picture", &picture)?;
    let image = host.tools.call("blocks__image", "{}")?;
    let numbers = host.tools.call("blocks__numbers", "{}")?.to_text();
    let numbers: Value = serde_json::from_str(&numbers)?;
    let relayed = host.tools.call("blocks__relay", r#"{"tool":"snap"}"#)?;
    Ok([
        picture,
        image,
        ToolOutput::text(numbers.to_string()),
        relayed,
    ])
}

/// What [`content_tools`] must give, whatever the language.
fn expected_content() -> [ToolOutput; 4] {
    let every_byte: Vec<u8> = (0..=u8::MAX).collect();
    [
        // Bytes of every value: an image crosses the boundary as it is.
        ToolOutput::new(vec![
            Content::text("a picture of 256 bytes"),
            Content::image("image/png", every_byte),
        ]),
        ToolOutput::from(Content::image("image/gif", *b"GIF89a")),
        // A list of anything but blocks is what it always was: JSON, as one block of text.
        ToolOutput::text("[1,2,3]"),
        // The add-on was handed the blocks of the tool it called, and passed the image on.
        ToolOutput::new(vec![
            Content::text("the view\n[image: image/png, 8 bytes]"),
            Content::text("the view"),
            Content::image("image/png", PNG),
        ]),
    ]
}

const BLOCKS: &str = r"
return {
  tools: {
    picture: {
      description: 'A caption and an image made of the bytes given.',
      run({ bytes }) {
        return [Content.text(`a picture of ${bytes.length} bytes`), Content.image('image/png', bytes)];
      },
    },
    image: {
      description: 'One image, on its own.',
      run() { return Content.image('image/gif', new TextEncoder().encode('GIF89a')); },
    },
    numbers: {
      description: 'A list that is not content blocks, so JSON.',
      run() { return [1, 2, 3]; },
    },
    relay: {
      description: 'Call a tool; return what it said as text, then its blocks as they came.',
      run({ tool }) {
        const blocks = host.tools.call(tool, '{}');
        const passed = blocks.map((block) =>
          block.tag === 'image' ? Content.image(block.val.mimeType, block.val.data) : Content.text(block.val));
        return [Content.text(Content.textOf(blocks)), ...passed];
      },
    },
  },
};";

#[test]
fn a_javascript_tool_returns_and_receives_content_blocks() {
    let dir = scratch("script-host-blocks");
    let mut host = host(Arc::new(EventStream::new())).unwrap();
    snap(&host).unwrap();
    let grants = [("tools", Scope::none().allow("snap"))];
    let Some(blocks) = automation(&dir, "blocks", BLOCKS, &grants).unwrap() else {
        return;
    };
    let id = host.app.plugin(blocks);
    assert_eq!(host.app.state(id), Some(&FiberState::Active));

    assert_eq!(content_tools(&host).unwrap(), expected_content());
}

#[test]
fn a_python_tool_returns_and_receives_content_blocks() {
    let Some(component) = guest("blocks_py") else {
        return;
    };
    let dir = scratch("blocks-py");
    let mut host = host(Arc::new(EventStream::new())).unwrap();
    snap(&host).unwrap();
    let blocks = WasmRuntime::cached(compile_cache())
        .unwrap()
        .with_root(&dir)
        .load(component)
        .unwrap()
        .named("blocks")
        .grant("tools", Scope::none().allow("snap"));
    let id = host.app.plugin(blocks);
    assert_eq!(host.app.state(id), Some(&FiberState::Active));

    assert_eq!(content_tools(&host).unwrap(), expected_content());
}
