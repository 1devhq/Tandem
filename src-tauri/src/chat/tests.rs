use super::*;
use crate::store::Agent;
use std::{
    sync::atomic::AtomicUsize,
    thread,
    time::{Duration, Instant},
};
const LOCAL: &str = "ollama:qwen3:4b";
const OTHER: &str = "ollama:second:v2";

#[derive(Default)]
struct Fake {
    calls: AtomicUsize,
}
impl Provider for Fake {
    fn catalog(&self) -> Catalog {
        unreachable!()
    }
    fn answer(&self, _: &Path, pid: &str, prompt: &str, cancel: &AtomicBool) -> Res<Answer> {
        assert!(prompt.starts_with(&format!("Your participant ID: {pid}\n")));
        assert!(prompt.contains("Chat roster: user,"));
        let n = self.calls.fetch_add(1, Ordering::AcqRel);
        if prompt.ends_with("block") {
            while !cancel.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(3));
            }
            return Err("cancelled".into());
        }
        if pid == LOCAL && prompt.ends_with("race") {
            thread::sleep(Duration::from_millis(120))
        }
        if pid == OTHER && prompt.ends_with("race") {
            return Err("model offline".into());
        }
        Ok((format!("{pid} reply {n}"), Some(pid.into())))
    }
}
fn wait(mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
}
fn send(body: &str, pids: &[&str]) -> Action {
    Action::Send {
        body: body.into(),
        targets: pids.iter().map(|s| s.to_string()).collect(),
        parent: None,
        collaboration: Collaboration::default(),
    }
}
fn chat() -> Chat {
    let mut c = Chat::new("/project".into(), "First".into());
    c.participants.extend([LOCAL.into(), OTHER.into()]);
    c
}
fn patch(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}
#[test]
fn isolated_targets_late_answers_partial_failure_and_retry() {
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let a = db.insert_chat(chat()).unwrap();
    let b = db.insert_chat(chat()).unwrap();
    let fake = Arc::new(Fake::default());
    let service = Arc::new(Chats::new(fake.clone()));
    let submit = |c: &Chat, act| {
        service.submit(
            db.clone(),
            c.workspace.clone(),
            c.id.clone(),
            act,
            false,
            Arc::new(|| {}),
        )
    };
    let queued = submit(&a, send("race", &[LOCAL, OTHER])).unwrap();
    let local = queued.messages[1].request_id.clone().unwrap();
    let failed = queued.messages[2].request_id.clone().unwrap();
    submit(&b, send("private", &[OTHER])).unwrap();
    let get = |c: &Chat| db.chat(&c.workspace, &c.id).unwrap();
    wait(|| get(&a).messages[2].status == "failed" && get(&b).messages[1].status == "done");
    wait(|| get(&a).messages[1].status == "done");
    assert!(submit(&b, Action::Retry(failed.clone())).is_err());
    assert!(submit(&a, Action::Retry(local)).is_err());
    let revised = submit(&a, Action::Retry(failed.clone())).unwrap();
    assert_ne!(revised.messages[2].request_id.as_ref(), Some(&failed));
    assert_eq!(revised.messages.len(), 3);
    wait(|| get(&a).messages[2].status == "failed");
    let mut first = get(&a);
    first.instructions = "design".into();
    first.pins.push("contract".into());
    let quote = first.messages[1].id.clone();
    let context = first.preview("what breaks?", Some(&quote)).unwrap().prompt;
    assert!(
        context.contains("design")
            && context.contains("contract")
            && context.contains("Quoted ollama:qwen3:4b")
            && !context.contains("private")
    );
    assert!(get(&b).preview("wrong", Some(&quote)).is_err());
    assert!(db.chat("/other", &a.id).is_err());
    let branch = first.branch(&quote, "fork".into()).unwrap();
    assert_eq!(branch.messages.len(), 2);
    assert_ne!(branch.messages[1].id, quote);
    assert_eq!(
        branch.messages[1].parent_id.as_ref(),
        Some(&branch.messages[0].id)
    );
    assert_eq!(fake.calls.load(Ordering::Acquire), 4);
}
#[test]
fn cancellation_stops_queued_and_running_jobs_and_local_mode_cannot_broadcast() {
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let mut c = chat();
    c.local_only = true;
    let c = db.insert_chat(c).unwrap();
    let fake = Arc::new(Fake::default());
    let service = Arc::new(Chats::new(fake.clone()));
    let submit = |action| {
        service.submit(
            db.clone(),
            c.workspace.clone(),
            c.id.clone(),
            action,
            true,
            Arc::new(|| {}),
        )
    };
    assert!(submit(send("private", &[LOCAL, "codex"])).is_err());
    assert!(submit(send("private", &["gemini"])).is_err());
    let first = submit(send("block", &[LOCAL])).unwrap();
    wait(|| fake.calls.load(Ordering::Acquire) == 1);
    let second = submit(send("follow-up", &[LOCAL])).unwrap();
    assert_eq!(second.messages[3].status, "queued");
    for m in [&second.messages[3], &first.messages[1]] {
        submit(Action::Cancel(m.request_id.clone().unwrap())).unwrap();
    }
    wait(|| service.queue.lock().unwrap().tokens.is_empty());
    assert_eq!(fake.calls.load(Ordering::Acquire), 1);
    assert_eq!(
        db.chat(&c.workspace, &c.id).unwrap().messages[1].status,
        "cancelled"
    );
    assert!(chat().authorize("gemini", false).is_err());
}
#[test]
fn migration_restart_and_explicit_null_keep_handoffs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("local.db");
    let mut c = chat();
    c.messages.push(Turn {
        requested_choice: ModelChoice::default(),
        inspect: false,
        id: id(),
        author: LOCAL.into(),
        body: String::new(),
        parent_id: None,
        targets: vec![],
        created_at: now(),
        status: "generating".into(),
        request_id: Some(id()),
        model: None,
        error: None,
        developer: false,
        usage: None,
        session_id: None,
        thinking: String::new(),
        activities: Vec::new(),
    });
    c.draft_parent_id = Some(c.messages[0].id.clone());
    c.patch(patch(json!({"draft":"draft","draftParentId":null})))
        .unwrap();
    assert!(c.draft_parent_id.is_none());
    assert!(c.patch(patch(json!({"messages":[]}))).is_err());
    {
        let db = Store::open(&path).unwrap();
        db.remember("/project").unwrap();
        db.send(Agent::Codex, Agent::Gemini, "handoff").unwrap();
        db.insert_chat(c).unwrap();
    }
    let db = Store::open(&path).unwrap();
    let restored = db.chats("/project").unwrap().remove(0);
    assert_eq!(db.last_workspace().unwrap().unwrap(), "/project");
    assert_eq!(db.list().unwrap().len(), 1);
    assert_eq!(restored.draft, "draft");
    assert_eq!(restored.messages[0].status, "failed");
}

#[test]
fn bounded_context_keeps_the_question_quote_and_pins_before_recent_history() {
    let mut c = chat();
    c.pins = vec!["keep this".into()];
    for n in 0..40 {
        c.messages.push(Turn {
        requested_choice: ModelChoice::default(),
            inspect: false,
            id: id(),
            author: "codex".into(),
            body: if n == 0 {
                "📁".repeat(20000)
            } else {
                format!("item {n}")
            },
            parent_id: None,
            targets: vec![],
            created_at: now(),
            status: "done".into(),
            request_id: None,
            model: None,
            error: None,
            developer: false,
            usage: None,
            session_id: None,
            thinking: String::new(),
            activities: Vec::new(),
        });
    }
    let p = c.preview("question", Some(&c.messages[0].id)).unwrap();
    assert!(
        p.prompt.len() <= 65536
            && p.prompt.ends_with("question")
            && p.prompt.contains("📁")
            && p.prompt.contains("keep this")
    );
    assert_eq!(p.omitted, 40);
    let recent = c.preview("question", None).unwrap();
    assert!(recent.prompt.contains("item 39") && !recent.prompt.contains("item 10"));
    assert_eq!(recent.omitted, 16);
}

#[test]
fn workspace_and_turn_ownership_cannot_be_rewritten_by_patch() {
    let mut c = chat();
    for value in [
        json!({"id":"fake"}),
        json!({"workspace":"/another"}),
        json!({"messages":[]}),
    ] {
        assert!(c.patch(patch(value)).is_err());
    }
    assert_eq!(c.workspace, "/project");
    assert!(!valid_tag("../secret"));
    assert!(!valid_tag("tag --flag"));
}

struct RoundProvider {
    prompts: Mutex<Vec<(String, String)>>,
}
impl Provider for RoundProvider {
    fn catalog(&self) -> Catalog {
        unreachable!()
    }
    fn answer(&self, _: &Path, pid: &str, prompt: &str, _: &AtomicBool) -> Res<Answer> {
        self.prompts
            .lock()
            .unwrap()
            .push((pid.into(), prompt.into()));
        // A marker in ordinary output must be treated as literal text, never a command.
        Ok((format!("Opinion from {pid}"), None))
    }
    fn answer_with_invoker(
        &self,
        _: &Path,
        pid: &str,
        prompt: &str,
        _: &AtomicBool,
        handler: &mut (dyn FnMut(Invocation) -> Res<String> + Send),
    ) -> Res<Answer> {
        self.prompts
            .lock()
            .unwrap()
            .push((pid.into(), prompt.into()));
        if prompt.ends_with("print marker only") {
            return Ok((
                r#"TANDEM_ASK {"target":"codex","question":"do not execute"}"#.into(),
                None,
            ));
        }
        let target = if pid == LOCAL { OTHER } else { LOCAL };
        let a = handler(Invocation {
            target: target.into(),
            last: 0,
            message: "What do you think?".into(),
            extra: 0,
        })?;
        let b = handler(Invocation {
            target: target.into(),
            last: 2,
            message: "One follow-up".into(),
            extra: 0,
        })?;
        assert!(handler(Invocation {
            target: target.into(),
            last: 1,
            message: String::new(),
            extra: 0
        })
        .is_err());
        Ok((format!("Opinion from {pid}: {a}; {b}"), None))
    }
}
#[test]
fn sequential_turns_observe_previous_answers_and_peer_calls_are_bounded() {
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let c = db.insert_chat(chat()).unwrap();
    let provider = Arc::new(RoundProvider {
        prompts: Mutex::default(),
    });
    let service = Arc::new(Chats::new(provider.clone()));
    let get = || db.chat(&c.workspace, &c.id).unwrap();
    let submit = |targets: Vec<String>, peers: Vec<String>, max_peer_calls| {
        service.submit(
            db.clone(),
            c.workspace.clone(),
            c.id.clone(),
            Action::Send {
                body: "Discuss the design".into(),
                parent: None,
                targets,
                collaboration: Collaboration {
                    model_choices: HashMap::new(),
                    inspect: false,
                    approval: approval::ApprovalMode::default(),
                    sequential: true,
                    peers,
                    max_peer_calls,
                    developer: false,
                    tvp: false,
                    browser: false,
                },
            },
            false,
            Arc::new(|| {}),
        )
    };
    submit(vec![LOCAL.into(), OTHER.into()], vec![], 0).unwrap();
    wait(|| {
        !service
            .queue
            .lock()
            .unwrap()
            .collaboration
            .contains_key(&c.id)
    });
    let first = provider.prompts.lock().unwrap().clone();
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].0, LOCAL);
    assert_eq!(first[1].0, OTHER);
    assert!(first[1].1.contains(&format!("Opinion from {LOCAL}")));
    assert!(!first[0].1.contains(&format!("Opinion from {OTHER}")));
    // Two extra turns max, even though both agents attempt to ask again.
    submit(vec![LOCAL.into()], vec![LOCAL.into(), OTHER.into()], 2).unwrap();
    wait(|| {
        !service
            .queue
            .lock()
            .unwrap()
            .collaboration
            .contains_key(&c.id)
    });
    let calls = provider.prompts.lock().unwrap().clone();
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[3].0, OTHER);
    assert_eq!(calls[4].0, OTHER);
    assert!(calls[3]
        .1
        .contains(&format!("{LOCAL} explicitly requested your opinion")));
    assert!(calls[3].1.contains("What do you think?"));
    assert!(!calls[3].1.contains("Discuss the design")); // custom-only
    assert!(calls[4].1.contains("Selected messages (2)"));
    assert!(calls[4].1.contains("One follow-up"));
    assert!(calls[4].1.contains("Opinion from"));
    assert!(!calls[4].1.contains("Allowed peer targets"));
    let finished = get();
    assert_eq!(
        finished
            .messages
            .iter()
            .filter(|m| m.author != "user" && !m.targets.is_empty())
            .count(),
        2
    );
    assert!(finished.messages.iter().all(|m| m.status == "done"));
    // A direct local prompt cannot authorize a remote peer implicitly.
    assert!(submit(vec![LOCAL.into()], vec!["codex".into()], 1).is_err());
}

#[test]
fn reply_text_cannot_invoke_a_peer_without_running_the_command() {
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let c = db.insert_chat(chat()).unwrap();
    let provider = Arc::new(RoundProvider {
        prompts: Mutex::default(),
    });
    let service = Arc::new(Chats::new(provider.clone()));
    service
        .submit(
            db.clone(),
            c.workspace.clone(),
            c.id.clone(),
            Action::Send {
                body: "print marker only".into(),
                parent: None,
                targets: vec![LOCAL.into()],
                collaboration: Collaboration {
                    model_choices: HashMap::new(),
                    inspect: false,
                    approval: approval::ApprovalMode::default(),
                    sequential: true,
                    peers: vec![LOCAL.into(), OTHER.into()],
                    max_peer_calls: 8,
                    developer: false,
                    tvp: false,
                    browser: false,
                },
            },
            false,
            Arc::new(|| {}),
        )
        .unwrap();
    wait(|| {
        !service
            .queue
            .lock()
            .unwrap()
            .collaboration
            .contains_key(&c.id)
    });
    let result = db.chat(&c.workspace, &c.id).unwrap();
    assert_eq!(result.messages.len(), 2);
    assert!(result.messages[1].body.starts_with("TANDEM_ASK"));
    assert_eq!(provider.prompts.lock().unwrap().len(), 1);
}

#[derive(Default)]
struct DeveloperProvider {
    calls: Mutex<Vec<(String, bool)>>,
    release: AtomicBool,
}
impl Provider for DeveloperProvider {
    fn catalog(&self) -> Catalog {
        unreachable!()
    }
    fn answer(&self, _: &Path, pid: &str, prompt: &str, _: &AtomicBool) -> Res<Answer> {
        assert!(!prompt.starts_with("DEVELOPER MODE:"));
        self.calls.lock().unwrap().push((pid.into(), false));
        Ok(("review only".into(), None))
    }
    fn answer_developer(&self, _: &Path, pid: &str, prompt: &str, _: &AtomicBool) -> Res<Answer> {
        assert!(prompt.starts_with("DEVELOPER MODE:"));
        self.calls.lock().unwrap().push((pid.into(), true));
        Ok(("edited project".into(), None))
    }
    fn answer_with_invoker_mode(
        &self,
        _: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        developer: bool,
        handler: &mut (dyn FnMut(Invocation) -> Res<String> + Send),
    ) -> Res<Answer> {
        assert!(developer);
        assert!(prompt.contains("DEVELOPER MODE:"));
        self.calls.lock().unwrap().push((pid.into(), true));
        while !self.release.load(Ordering::Acquire) && !cancel.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            handler(Invocation {
                target: "gemini".into(),
                last: 0,
                message: "Review only".into(),
                extra: 0
            })?,
            "review only"
        );
        Ok(("implemented and reviewed".into(), None))
    }
}
#[test]
fn developer_requires_confirmation_serializes_writers_and_peer_stays_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let a = db
        .insert_chat(Chat::new(ws.clone(), "developer".into()))
        .unwrap();
    let b = db
        .insert_chat(Chat::new(ws.clone(), "other".into()))
        .unwrap();
    let provider = Arc::new(DeveloperProvider::default());
    let service = Arc::new(Chats::new(provider.clone()));
    let dev = |targets: Vec<String>, count| Action::Send {
        body: "Implement and test".into(),
        parent: None,
        targets,
        collaboration: Collaboration {
                    model_choices: HashMap::new(),
            inspect: false,
            approval: approval::ApprovalMode::default(),
            sequential: true,
            peers: if count > 0 {
                vec!["codex".into(), "gemini".into()]
            } else {
                vec![]
            },
            max_peer_calls: count,
            developer: true,
            tvp: false,
            browser: false,
        },
    };
    let submit = |c: &Chat, act, confirmed| {
        service.submit(
            db.clone(),
            ws.clone(),
            c.id.clone(),
            act,
            confirmed,
            Arc::new(|| {}),
        )
    };
    assert!(submit(&a, dev(vec!["codex".into()], 1), false).is_err());
    assert!(db.chat(&ws, &a.id).unwrap().messages.is_empty());
    assert!(submit(&a, dev(vec![LOCAL.into()], 0), true).is_err());
    submit(&a, dev(vec!["codex".into()], 1), true).unwrap();
    wait(|| !provider.calls.lock().unwrap().is_empty());
    assert!(submit(&b, dev(vec!["gemini".into()], 0), true).is_err());
    provider.release.store(true, Ordering::Release);
    wait(|| {
        !service
            .queue
            .lock()
            .unwrap()
            .collaboration
            .contains_key(&a.id)
    });
    assert_eq!(
        *provider.calls.lock().unwrap(),
        vec![("codex".into(), true), ("gemini".into(), false)]
    );
    submit(&b, dev(vec!["codex".into(), "gemini".into()], 0), true).unwrap();
    wait(|| {
        !service
            .queue
            .lock()
            .unwrap()
            .collaboration
            .contains_key(&b.id)
    });
    assert_eq!(
        &provider.calls.lock().unwrap()[2..],
        &[("codex".into(), true), ("gemini".into(), true)]
    );
    submit(&b, send("ordinary chat", &["codex"]), true).unwrap();
    wait(|| provider.calls.lock().unwrap().len() == 5);
    assert_eq!(provider.calls.lock().unwrap()[4], ("codex".into(), false));
}

#[test]
fn move_chat_preserves_history_and_rejects_pending() {
    let db = Store::open(Path::new(":memory:")).unwrap();
    let mut c = Chat::new("/old".into(), "Move me".into());
    c.pins.push("keep".into());
    c.local_only = true;
    let mut message = Turn {
        requested_choice: ModelChoice::default(),
        inspect: false,
        id: id(),
        author: "user".into(),
        body: "history".into(),
        parent_id: None,
        targets: vec![],
        created_at: now(),
        status: "generating".into(),
        request_id: None,
        model: None,
        error: None,
        developer: false,
        usage: None,
        session_id: None,
        thinking: String::new(),
        activities: Vec::new(),
    };
    c.messages.push(message.clone());
    let c = db.insert_chat(c).unwrap();
    assert!(db.move_chat("/old", &c.id, "/new", "draft".into()).is_err());
    message.status = "done".into();
    db.edit("/old", &c.id, |chat| {
        chat.messages[0] = message;
        Ok(())
    })
    .unwrap();
    let moved = db.move_chat("/old", &c.id, "/new", "draft".into()).unwrap();
    assert_eq!(moved.id, c.id);
    assert_eq!(moved.messages[0].body, "history");
    assert_eq!(moved.pins, vec!["keep"]);
    assert!(moved.local_only);
    assert_eq!(moved.draft, "draft");
    assert!(db.chats("/old").unwrap().is_empty());
    assert_eq!(db.chats("/new").unwrap()[0].workspace, "/new");
    assert_eq!(db.last_workspace().unwrap().as_deref(), Some("/new"));
}

type SeenCall = (String, Option<String>, Option<String>, usize);

#[derive(Default)]
struct ResumableProvider {
    seen: Mutex<Vec<SeenCall>>,
    fail_resume: AtomicBool,
}
impl Provider for ResumableProvider {
    fn catalog(&self) -> Catalog {
        unreachable!()
    }
    fn answer(&self, _: &Path, _: &str, _: &str, _: &AtomicBool) -> Res<Answer> {
        unreachable!()
    }
    fn execute(
        &self,
        _: &Path,
        pid: &str,
        prompt: &str,
        _: &AtomicBool,
        options: &ExecutionOptions<'_>,
        _: Option<&mut (dyn FnMut(Invocation) -> Res<String> + Send)>,
    ) -> Res<Reply> {
        self.seen.lock().unwrap().push((
            pid.into(),
            options.resume_session_id.map(str::to_owned),
            options.delta_prompt.map(str::to_owned),
            options.delta_messages,
        ));
        let resumed = options.resume_session_id.is_some()
            && options.delta_prompt.is_some()
            && !self.fail_resume.load(Ordering::Acquire);
        let text = if resumed {
            "delta ok".into()
        } else {
            format!("full ok ({} bytes)", prompt.len())
        };
        Ok(Reply {
            text,
            model: Some(format!("{pid}-model")),
            session_id: Some(
                options
                    .resume_session_id
                    .filter(|_| resumed)
                    .unwrap_or("sess-1")
                    .into(),
            ),
            usage: Some(TokenUsage {
                input_tokens: if resumed { 42 } else { 420 },
                output_tokens: 18,
                cached_tokens: if resumed { 30 } else { 0 },
                total_tokens: if resumed { 60 } else { 438 },
                estimated: false,
                resumed,
                delta_messages: if resumed { options.delta_messages } else { 0 },
            }),
            resumed,
        })
    }
}

#[test]
fn token_telemetry_compact_context_and_resumable_delta_checkpoints() {
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let mut initial = Chat::new("/project".into(), "Efficiency".into());
    initial.participants.push("claude".into());
    initial.context_mode = "compact".into();
    let c = db.insert_chat(initial).unwrap();
    let provider = Arc::new(ResumableProvider::default());
    let service = Arc::new(Chats::new(provider.clone()));
    let submit = |body: &str, pid: &str| {
        service.submit(
            db.clone(),
            c.workspace.clone(),
            c.id.clone(),
            send(body, &[pid]),
            true,
            Arc::new(|| {}),
        )
    };
    let preview_before = db
        .chat(&c.workspace, &c.id)
        .unwrap()
        .preview("hello", None)
        .unwrap();
    assert_eq!(preview_before.context_mode, "compact");
    assert!(!preview_before.delta_ready);
    assert!(preview_before.estimated_tokens > 0);

    submit("first question", "claude").unwrap();
    wait(|| db.chat(&c.workspace, &c.id).unwrap().messages[1].status == "done");
    let after_first = db.chat(&c.workspace, &c.id).unwrap();
    assert_eq!(
        after_first.sessions.get("claude").unwrap().session_id,
        "sess-1"
    );
    assert_eq!(after_first.sessions.get("claude").unwrap().resumed_count, 0);
    assert_eq!(
        after_first.messages[1].usage.as_ref().unwrap().total_tokens,
        438
    );
    assert!(!after_first.messages[1].usage.as_ref().unwrap().resumed);

    let preview_ready = after_first.preview("second question", None).unwrap();
    assert!(preview_ready.delta_ready);

    // Second turn resumes sess-1 with incremental delta prompt.
    submit("second question", "claude").unwrap();
    wait(|| db.chat(&c.workspace, &c.id).unwrap().messages[3].status == "done");
    let after_second = db.chat(&c.workspace, &c.id).unwrap();
    assert_eq!(
        after_second.sessions.get("claude").unwrap().resumed_count,
        1
    );
    assert!(after_second.messages[3].usage.as_ref().unwrap().resumed);
    let seen = provider.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].1, None);
    assert_eq!(seen[1].1.as_deref(), Some("sess-1"));
    assert!(seen[1].2.as_deref().unwrap().contains("second question"));

    // Changing instructions invalidates context_hash so next turn cannot silently reuse stale context.
    db.edit(&c.workspace, &c.id, |chat| {
        chat.patch(patch(json!({"instructions":"new rules"})))
    })
    .unwrap();
    let invalidated = db.chat(&c.workspace, &c.id).unwrap();
    assert!(invalidated
        .delta_prompt("claude", "third", None, false)
        .is_none());
    assert!(!invalidated.preview("third", None).unwrap().delta_ready);
}

#[test]
fn claude_is_supported_external_developer_participant() {
    assert!(participant("claude"));
    assert!(is_cli_developer_participant("claude"));
    assert!(!is_local("claude"));
}

#[derive(Default)]
struct TvpAndBrowserTestProvider {
    seen_flags: Mutex<Vec<(String, bool, bool)>>,
}
impl Provider for TvpAndBrowserTestProvider {
    fn catalog(&self) -> Catalog {
        unreachable!()
    }
    fn answer(&self, _: &Path, _: &str, _: &str, _: &AtomicBool) -> Res<Answer> {
        unreachable!()
    }
    fn execute_with_calls(
        &self,
        _: &Path,
        pid: &str,
        _: &str,
        _: &AtomicBool,
        options: &ExecutionOptions<'_>,
        _: bool,
        handler: Option<&mut (dyn FnMut(invoke::BridgeCall) -> Res<String> + Send)>,
    ) -> Res<Reply> {
        self.seen_flags.lock().unwrap().push((
            pid.into(),
            options.tvp_enabled,
            options.browser_enabled,
        ));
        if let Some(h) = handler {
            if options.tvp_enabled {
                // Move cursor twice without id -> must reuse single stable cursor:<author>
                let first = h(invoke::BridgeCall::Tvp(crate::tvp::TvpToolRequest::Draw(
                    crate::tvp::TvpDrawArgs {
                        id: None,
                        plane: Some(1),
                        kind: "cursor".into(),
                        title: "Point A".into(),
                        color: None,
                        window_anchor: None,
                        payload: json!({"x": 0.25, "y": 0.35}),
                        visible: true,
                    },
                )))?;
                let expected_cursor_id = format!("cursor:{pid}");
                assert!(first.contains(&expected_cursor_id));
                let second = h(invoke::BridgeCall::Tvp(crate::tvp::TvpToolRequest::Draw(
                    crate::tvp::TvpDrawArgs {
                        id: None,
                        plane: Some(1),
                        kind: "cursor".into(),
                        title: "Point B".into(),
                        color: None,
                        window_anchor: None,
                        payload: json!({"x": 0.65, "y": 0.55}),
                        visible: true,
                    },
                )))?;
                assert!(second.contains(&expected_cursor_id));
            }
            if options.browser_enabled {
                let status = h(invoke::BridgeCall::Browser(
                    crate::browser::BrowserToolRequest::Status,
                ))?;
                assert!(status.contains("profileDir"));
            }
        }
        Ok(Reply {
            text: "drew and checked browser".into(),
            ..Default::default()
        })
    }
}

#[test]
fn tvp_and_browser_bridge_dispatch_and_local_only_disables_browser() {
    use std::sync::atomic::AtomicUsize;
    let db = Arc::new(Store::open(Path::new(":memory:")).unwrap());
    let mut initial = Chat::new("/project".into(), "TVP + Browser".into());
    initial.participants.push(LOCAL.into());
    let c = db.insert_chat(initial).unwrap();
    let provider = Arc::new(TvpAndBrowserTestProvider::default());
    let service = Arc::new(Chats::new(provider.clone()));
    let tvp_notifies = Arc::new(AtomicUsize::new(0));
    let tvp_notifies_clone = tvp_notifies.clone();

    // Non-local send with TVP + Browser enabled
    service
        .submit_with_tvp_notify(
            db.clone(),
            c.workspace.clone(),
            c.id.clone(),
            Action::Send {
                body: "Draw cursor and check browser".into(),
                parent: None,
                targets: vec!["gemini".into()],
                collaboration: Collaboration {
                    model_choices: HashMap::new(),
                    inspect: false,
                    approval: approval::ApprovalMode::default(),
                    sequential: false,
                    peers: vec![],
                    max_peer_calls: 0,
                    developer: false,
                    tvp: true,
                    browser: true,
                },
            },
            true,
            Arc::new(|| {}),
            Arc::new(move || {
                tvp_notifies_clone.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
    wait(|| db.chat(&c.workspace, &c.id).unwrap().messages[1].status == "done");

    // Two cursor draws without explicit id must collapse into one reusable cursor:gemini item
    let items = db.list_tvp("/project").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "cursor:gemini");
    assert_eq!(items[0].title, "Point B");
    assert_eq!(tvp_notifies.load(Ordering::Relaxed), 2);

    // Local-only chat must force browser=false even if requested
    let mut local_chat = Chat::new("/project".into(), "Local only".into());
    local_chat.local_only = true;
    local_chat.participants = vec![LOCAL.into()];
    let lc = db.insert_chat(local_chat).unwrap();
    service
        .submit(
            db.clone(),
            lc.workspace.clone(),
            lc.id.clone(),
            Action::Send {
                body: "Local check".into(),
                parent: None,
                targets: vec![LOCAL.into()],
                collaboration: Collaboration {
                    model_choices: HashMap::new(),
                    inspect: false,
                    approval: approval::ApprovalMode::default(),
                    sequential: false,
                    peers: vec![],
                    max_peer_calls: 0,
                    developer: false,
                    tvp: true,
                    browser: true,
                },
            },
            true,
            Arc::new(|| {}),
        )
        .unwrap();
    wait(|| db.chat(&lc.workspace, &lc.id).unwrap().messages[1].status == "done");

    let seen = provider.seen_flags.lock().unwrap().clone();
    assert_eq!(seen[0], ("gemini".into(), true, true));
    assert_eq!(seen[1], (LOCAL.into(), true, false));
}
