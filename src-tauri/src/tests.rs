use super::*;
use serde_json::{json, Value};
use tauri::{
    ipc::CallbackFn, test::*, webview::InvokeRequest, WebviewWindow, WebviewWindowBuilder,
};

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) { "http://tauri.localhost" } else { "tauri://localhost" }
                .parse().unwrap(),
            body: body.into(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|v| v.deserialize().unwrap())
}

#[test]
fn ipc_round_trip_across_app_instances() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        let db = Store::open(&dir.path().join("test.sqlite")).unwrap();
        let app = commands(mock_builder())
            .manage(Arc::new(db))
            .build(mock_context(noop_assets()))
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        (app, window)
    };
    let saved = {
        let (_app, w) = open();
        assert_eq!(invoke(&w, "list_messages", json!({})).unwrap(), json!([]));
        for (sender, body) in [("unknown", "test"), ("gemini", "test"), ("codex", " \n")] {
            assert!(invoke(
                &w,
                "send_message",
                json!({"sender":sender,"recipient":"gemini","body":body})
            )
            .unwrap_err()
            .is_string());
        }
        let mut expected =
            json!({"sender":"codex","recipient":"gemini","body":"  ✓ 'test'\nsecond line "});
        let result = invoke(&w, "send_message", expected.clone()).unwrap();
        expected["id"] = json!(1);
        expected["createdAt"] = result["createdAt"].clone();
        assert!(expected["createdAt"].as_str().unwrap().ends_with('Z'));
        assert_eq!(expected, result);
        let statuses = invoke(&w, "probe_agents", json!({})).unwrap();
        for (i, agent) in ["codex", "gemini"].iter().enumerate() {
            assert_eq!(statuses[i]["agent"], *agent);
            assert!(statuses[i]["available"].is_boolean());
        }
        println!("CLI discovery: {statuses}");
        result
    };
    let (_app, w) = open();
    assert_eq!(
        invoke(&w, "list_messages", json!({})).unwrap(),
        json!([saved])
    );
}

#[test]
fn concurrent_writes_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite");
    let db = Store::open(&path).unwrap();
    std::thread::scope(|scope| {
        for n in 0..16 {
            let db = &db;
            scope.spawn(move || {
                db.send(Agent::Gemini, Agent::Codex, &n.to_string())
                    .unwrap()
            });
        }
    });
    drop(db);
    let rows = Store::open(&path).unwrap().list().unwrap();
    assert_eq!(rows.len(), 16);
    assert!(rows.windows(2).all(|pair| pair[0].id < pair[1].id));
}

#[test]
fn failed_commit_leaves_no_phantom_handoff() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("locked.sqlite");
    let db = Store::open(&path).unwrap();
    let reader = rusqlite::Connection::open(&path).unwrap();
    reader
        .execute_batch("BEGIN; SELECT * FROM messages;")
        .unwrap();
    let err = db.send(Agent::Codex, Agent::Gemini, "locked").unwrap_err();
    assert!(err.contains("locked"), "{err}");
    reader.execute_batch("ROLLBACK").unwrap();
    assert!(db.list().unwrap().is_empty());
    let saved = db.send(Agent::Gemini, Agent::Codex, "retry").unwrap();
    assert_eq!(db.list().unwrap(), vec![saved]);
}

#[test]
fn terminal_ipc_rejects_unselected_paths_and_stale_or_oversized_writes() {
    let state = Arc::new(Terminals::new(vec![]));
    let app = commands(mock_builder())
        .manage(state.clone())
        .build(mock_context(noop_assets()))
        .unwrap();
    let w = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    assert_eq!(invoke(&w, "get_workspace", json!({})), Ok(Value::Null));
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().canonicalize().unwrap().to_str().unwrap().to_owned();
    let start = json!({"agent":"codex","workspace":workspace,"cols":80,"rows":24});
    assert!(invoke(&w, "start_session", start.clone())
        .unwrap_err()
        .as_str()
        .unwrap()
        .contains("project"));
    let selected = state.select(dir.path()).unwrap();
    assert_eq!(invoke(&w, "get_workspace", json!({})), Ok(json!(selected)));
    assert!(invoke(&w, "start_session", start)
        .unwrap_err()
        .as_str()
        .unwrap()
        .contains("executable"));
    assert_eq!(invoke(&w, "list_sessions", json!({})), Ok(json!([])));
    for (cmd, payload, reason) in [
        (
            "write_input",
            json!({"sessionId":"gone","data":"a"}),
            "active",
        ),
        (
            "write_input",
            json!({"sessionId":"gone","data":"✓".repeat(22000)}),
            "64 KiB",
        ),
        (
            "resize_session",
            json!({"sessionId":"gone","cols":80,"rows":0}),
            "dimensions",
        ),
        ("stop_session", json!({"sessionId":"gone"}), "active"),
    ] {
        let error = invoke(&w, cmd, payload).unwrap_err();
        assert!(
            error.as_str().unwrap().contains(reason),
            "{cmd} returned {error}"
        );
    }
}

#[test]
fn collaboration_over_ipc_routes_peer_request_as_agent_message() {
    use std::{path::Path, sync::atomic::AtomicBool};
    struct Fixture;
    impl chat::Provider for Fixture {
        fn catalog(&self) -> chat::Catalog {
            unreachable!()
        }
        fn answer(
            &self,
            _: &Path,
            pid: &str,
            prompt: &str,
            _: &AtomicBool,
        ) -> Result<chat::Answer, String> {
            if pid == "codex"
                && prompt.contains("gemini explicitly requested")
                && prompt.ends_with("check the design")
            {
                Ok(("Reviewed.".into(), None))
            } else {
                Err("Fixture received wrong context.".into())
            }
        }
        fn answer_with_invoker(
            &self,
            _: &Path,
            pid: &str,
            _: &str,
            _: &AtomicBool,
            handler: &mut (dyn FnMut(chat::Invocation) -> Result<String, String> + Send),
        ) -> Result<chat::Answer, String> {
            assert_eq!(pid, "gemini");
            let reply = handler(chat::Invocation {
                target: "codex".into(),
                last: 0,
                message: "check the design".into(),
                extra: 0,
            })?;
            Ok((format!("Got peer reply: {reply}"), None))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let terminals = Arc::new(Terminals::new(vec![]));
    let workspace = terminals.select(dir.path()).unwrap();
    let chats = Arc::new(chat::Chats::new(Arc::new(Fixture)));
    let app = commands(mock_builder())
        .manage(Arc::new(Store::open(Path::new(":memory:")).unwrap()))
        .manage(terminals)
        .manage(chats.clone())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let conversation = invoke(
        &window,
        "create_chat",
        json!({"workspace":workspace,"title":"round test"}),
    )
    .unwrap();
    let payload = json!({"workspace":workspace,"chatId":conversation["id"],"body":"ask Codex","parentId":null,"targets":["gemini"],"confirmExternal":true,"collaboration":{"sequential":true,"peers":["gemini","codex"],"maxPeerCalls":1}});
    invoke(&window, "send_chat", payload).unwrap();
    let mut success = false;
    for _ in 0..120 {
        let result = invoke(&window, "list_chats", json!({"workspace":workspace})).unwrap();
        let messages = result[0]["messages"].as_array().unwrap();
        if messages.len() == 4 && messages[3]["status"] == "done" && messages[1]["status"] == "done"
        {
            assert_eq!(messages[2]["author"], "gemini");
            assert_eq!(messages[2]["targets"], json!(["codex"]));
            assert_eq!(messages[3]["body"], "Reviewed.");
            assert_eq!(messages[1]["body"], "Got peer reply: Reviewed.");
            success = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    chats.shutdown();
    assert!(success, "Peer call did not finish");
}
