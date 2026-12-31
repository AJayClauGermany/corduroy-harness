//! A chat command whose plugin does not answer (a prototype: H21; X47).

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use corduroy_experimental::chat_commands::{self, SERVICE, TYPED};
use corduroy_harness::core::{CallError, Query, Service, SessionId, call};
use corduroy_harness::{Harness, MAIN};
use corduroy_scripted::ScriptedProvider;

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_does_not_answer_is_told_to_stop_and_the_person_goes_on() {
    let harness = Harness::new(Arc::new(ScriptedProvider::new(Vec::new()))).unwrap();
    let (at_it, working) = tokio::sync::oneshot::channel();
    let at_it = std::sync::Mutex::new(Some(at_it));
    let (tell, told) = channel();
    let slow: Arc<dyn Service> = Arc::new(move |_: &str, method: &str, _: &str| {
        if method == "list" {
            return Ok(r#"[{"name": "think", "does": "thinks"}]"#.to_owned());
        }
        let first = at_it.lock().unwrap().take();
        if let Some(at_it) = first {
            at_it.send(()).unwrap();
        }
        while !call::stopping() {
            thread::sleep(Duration::from_millis(5));
        }
        tell.send(call::served().map(|served| served.session().clone()))
            .unwrap();
        Err(CallError::Failed("stopped".to_owned()))
    });
    harness
        .services()
        .insert(format!("{SERVICE}slow"), slow)
        .unwrap();
    let main = SessionId::new(MAIN);

    let offered = chat_commands::offered(&harness, &[]).await.unwrap();
    let think = offered.find("think").unwrap();
    // The person gives up once the plugin is at it.
    let given_up = async {
        working.await.unwrap();
    };
    let came = chat_commands::typed(&harness, &main, (think, ""), given_up)
        .await
        .unwrap();

    assert_eq!(came, Err("stopped waiting for it".to_owned()));
    // It was told, and it knew which session it was called for.
    let session = told.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(session, Some(main));
    let typed = harness.events().read(&Query::all().topics(TYPED)).unwrap();
    assert_eq!(typed.len(), 1);
    assert!(typed[0].payload.contains(r#""came":"failed""#));
}
