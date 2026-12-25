//! A prototype (B10 in `docs/open-questions.md`; X30 in `docs/prototypes.md`): the prompt
//! parts that vary are sent after the conversation, so that each request begins with what the
//! request before it held, which is what a model's cache holds.
//!
//! Each test measures the same agent both ways: how many characters each request shares with
//! the one before it.

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use corduroy_experimental::PROMPT_ORDER;
use corduroy_experimental::prompt_order::PROMPT_ORDER as LAYER;
use corduroy_harness::Harness;
use corduroy_harness::core::{
    Context, Message, PROMPTS, PluginError, PromptPart, Prompts, TOOLS, ToolSpec, Tools, plugin_fn,
    tool_fn,
};
use corduroy_scripted::{ScriptedProvider, call, say};
use corduroy_std::{Asked, Extensions, Places};
use serde_json::json;

/// A part that says it changes on every request, early in the alphabet.
struct Clock(AtomicU32);

impl PromptPart for Clock {
    fn render(&self) -> Option<String> {
        let tick = self.0.fetch_add(1, Ordering::Relaxed);
        Some(format!("It is tick {tick}."))
    }

    fn varies(&self) -> bool {
        true
    }
}

/// What every request of the agent sends: a long steady guide, a clock that says it varies,
/// and notes that change when the model saves one but do not say so.
fn parts(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let prompts = ctx.injected::<Prompts>(PROMPTS)?;
    prompts.register(ctx, "a-clock", Arc::new(Clock(AtomicU32::new(0))))?;
    let guide = "Follow the house style. ".repeat(40);
    prompts.register(ctx, "guide", Arc::new(move || Some(guide.clone())))?;
    let saved = Arc::new(AtomicU32::new(0));
    let shown = Arc::clone(&saved);
    prompts.register(
        ctx,
        "notes",
        Arc::new(move || {
            let count = shown.load(Ordering::Relaxed);
            (count > 0).then(|| format!("{count} notes saved."))
        }),
    )?;
    prompts.register(
        ctx,
        "skills",
        Arc::new(|| Some("You know these skills: ".repeat(20))),
    )?;
    let tools = ctx.injected::<Tools>(TOOLS)?;
    tools.register(
        ctx,
        "save",
        Arc::new(tool_fn(
            ToolSpec::new("save", "Save a note.", r#"{"type":"object"}"#),
            move |_| {
                saved.fetch_add(1, Ordering::Relaxed);
                Ok("saved".to_owned())
            },
        )),
    )?;
    Ok(())
}

/// Each request of the agent, in one session and then in another, with the parts that vary
/// sent last or not: its system prompt, and the text of its messages.
async fn sent(varying_last: bool) -> Result<Vec<(String, Vec<String>)>, Box<dyn Error>> {
    let replies: Vec<Message> = vec![
        call("1", "save", &json!({})),
        say("looked"),
        call("2", "save", &json!({})),
        say("done"),
        say("elsewhere"),
    ];
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))?
        .with_system_prompt("You are a careful agent.");
    harness.plugin(plugin_fn("parts", &[PROMPTS, TOOLS], parts));
    if varying_last {
        let places = Places::new(std::env::temp_dir(), None);
        let asked = Asked {
            name: LAYER,
            config: &json!({}),
            places: &places,
        };
        let plugin = corduroy_experimental::kinds(Extensions::builtin())
            .build(PROMPT_ORDER, &asked)
            .ok_or("no kind")??;
        harness.plugin(plugin);
    }
    harness.run("save a note").await?;
    harness.run("save another").await?;
    let other = harness.start_session("other", None)?;
    harness.run_in(&other, "look").await?;
    Ok(model
        .requests()
        .into_iter()
        .map(|request| {
            let messages = request.conversation.iter().map(|said| format!("{said:?}"));
            (request.system, messages.collect())
        })
        .collect())
}

/// How many characters each request but the first begins with that the one before it held,
/// and how many it is, in the session the first requests are of.
fn kept(sent: &[(String, Vec<String>)]) -> (usize, usize) {
    let whole: Vec<String> = sent
        .iter()
        .take(4)
        .map(|(system, messages)| format!("{system}{}", messages.concat()))
        .collect();
    whole.windows(2).fold((0, 0), |(kept, all), pair| {
        let [before, after] = pair else {
            return (kept, all);
        };
        let same = before
            .chars()
            .zip(after.chars())
            .take_while(|(a, b)| a == b)
            .count();
        (kept + same, all + after.chars().count())
    })
}

#[tokio::test]
async fn parts_that_vary_sent_after_the_conversation_keep_the_rest_the_same() {
    // By name, the clock changes every request just after the host's text, and nothing
    // after it is ever kept.
    let (same, all) = kept(&sent(false).await.unwrap());
    assert!(same * 10 < all, "{same} of {all}");

    // Sent last, what is not kept is what is new, and what varies.
    let (same, all) = kept(&sent(true).await.unwrap());
    assert!(same * 10 > all * 8, "{same} of {all}");
}

#[tokio::test]
async fn a_part_seen_to_change_leaves_the_system_prompt() {
    let sent = sent(true).await.unwrap();

    // The clock says it varies, so it is never in the system prompt. The notes said nothing
    // at first, then something: seen to change, they are never in it either.
    for (system, messages) in &sent {
        assert!(system.contains("You know these skills"), "{system}");
        assert!(!system.contains("It is tick") && !system.contains("notes saved"));
        let last = messages.last().unwrap();
        assert!(
            last.contains("Not from the person") && last.contains("It is tick"),
            "{last}"
        );
    }
    // What was seen in one session holds in the next, from its first request.
    let last = sent.last().unwrap().1.last().unwrap();
    assert!(last.contains("2 notes saved."), "{last}");
    // The message is the request's alone: one of them, at the end.
    let (_, messages) = &sent[3];
    let notes = messages.iter().filter(|text| text.contains("It is tick"));
    assert_eq!(notes.count(), 1);
}
