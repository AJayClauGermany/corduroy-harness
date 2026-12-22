//! A prototype (B10 in `docs/open-questions.md`; X30 in `docs/prototypes.md`): the prompt
//! parts that stay the same are sent before those that vary, so that more of each request
//! is what the request before began with, which is what a provider's cache holds.
//!
//! Each test measures the same agent both ways: how many characters of the system prompt
//! each request shares with the one before it.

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
use corduroy_harness::scripted::{ScriptedProvider, call, say};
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

/// The system prompt of each request of the agent, in one session and then in another, with
/// the parts that vary sent last or not.
async fn prompts_sent(steady_first: bool) -> Result<Vec<String>, Box<dyn Error>> {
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
    if steady_first {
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
        .map(|request| request.system)
        .collect())
}

/// How many characters each request's system prompt shares with the request before it.
fn shared(sent: &[String]) -> Vec<usize> {
    sent.windows(2)
        .filter_map(|pair| {
            let [before, after] = pair else { return None };
            Some(
                before
                    .chars()
                    .zip(after.chars())
                    .take_while(|(a, b)| a == b)
                    .count(),
            )
        })
        .collect()
}

#[tokio::test]
async fn steady_parts_first_keep_more_of_each_prompt_the_same() {
    let by_name = shared(&prompts_sent(false).await.unwrap());
    let steady_first = shared(&prompts_sent(true).await.unwrap());

    // By name, the clock changes every request just after the host's text: nothing of the
    // guide or the skills is ever the same prefix.
    let host = "You are a careful agent.\n\n".len();
    assert!(
        by_name
            .iter()
            .all(|&kept| kept < host + "It is tick ".len() + 1)
    );
    // Steady first, the guide and the skills are kept on every request.
    assert!(steady_first.iter().all(|&kept| kept > 1_000));
    assert!(steady_first.iter().sum::<usize>() > 10 * by_name.iter().sum::<usize>());
}

#[tokio::test]
async fn a_part_seen_to_change_is_sent_after_the_steady_ones() {
    let sent = prompts_sent(true).await.unwrap();

    // The notes said nothing at first, then something: seen to change, they follow the
    // skills, and so does the clock. What was seen in one session holds in the next, from
    // its first request.
    let last = sent.last().unwrap();
    let skills = last.find("You know these skills").unwrap();
    let notes = last.find("notes saved").unwrap();
    let clock = last.find("It is tick").unwrap();
    assert!(skills < clock && clock < notes);
    // By name the notes come before the skills.
    let by_name = prompts_sent(false).await.unwrap();
    let last = by_name.last().unwrap();
    assert!(last.find("notes saved").unwrap() < last.find("You know these skills").unwrap());
}
