use super::*;
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
use Agent::*;

fn fixture() -> (tempfile::TempDir, Terminals, String) {
    let dir = tempfile::tempdir().unwrap();
    let state = Terminals::new(vec![dir.path().to_owned()]);
    let path = state.select(dir.path()).unwrap();
    (dir, state, path)
}

fn script(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn send(state: &Terminals, s: &Session, data: &str) -> Result<(), String> {
    tauri::async_runtime::block_on(state.request(&s.session_id, Action::Input(data.into())))
}

#[test]
fn invalid_or_unavailable_launch_does_not_reserve_slot() {
    let (dir, state, path) = fixture();
    let start = |dir: String| state.start(Codex, dir, 80, 24, |_| Ok(()));
    assert!(start(path.clone()).is_err());
    script(dir.path(), "codex", "#!/does/not/exist\n");
    assert!(state.select(&dir.path().join("codex")).is_err());
    assert!(start(path.clone()).unwrap_err().contains("Cannot launch"));
    assert!(start("/".into()).is_err());
    assert!(pty::size(0, 24).is_err() && pty::size(80, 1001).is_err());
    assert!(state.lock().live.is_empty());
}

#[test]
fn concurrent_ttys_are_isolated_and_ordered() {
    let (dir, state, path) = fixture();
    let (tx, rx) = mpsc::channel();
    let start = |agent, name| {
        script(
            dir.path(),
            name,
            r#"#!/bin/sh
test -t 0 && test -t 1 && test -t 2 || exit 12
IFS= read -r line
/bin/stty size
printf '%s:%s:%s\n' "${0##*/}" "$line" "$PWD"
exit 7
"#,
        );
        let sender = tx.clone();
        state
            .start(agent, path.clone(), 80, 24, move |e| {
                sender.send(e).map_err(|_| "closed".into())
            })
            .unwrap()
    };
    let a = start(Codex, "codex");
    let b = start(Gemini, "agy");
    assert_ne!(a.session_id, b.session_id);
    assert!(state
        .start(Codex, path.clone(), 80, 24, |_| Ok(()))
        .is_err());
    assert!(state.select(dir.path()).is_err());
    tauri::async_runtime::block_on(
        state.request(&a.session_id, Action::Resize(pty::size(90, 32).unwrap())),
    )
    .unwrap();
    send(&state, &a, "alpha\r").unwrap();
    send(&state, &b, "beta\r").unwrap();
    let mut text = [String::new(), String::new()];
    let mut next = [1, 1];
    let mut ended = [false, false];
    while ended != [true, true] {
        let event = rx.recv_timeout(Duration::from_secs(4)).unwrap();
        let (agent, id, seq) = match &event {
            Event::Output {
                agent,
                session_id,
                seq,
                ..
            }
            | Event::Exit {
                agent,
                session_id,
                seq,
                ..
            } => (*agent, session_id, *seq),
        };
        let i = usize::from(agent == Gemini);
        assert_eq!(id, &[&a, &b][i].session_id);
        assert!(!ended[i]);
        assert_eq!(seq, next[i]);
        next[i] += 1;
        match event {
            Event::Output { data, .. } => text[i].push_str(&data),
            Event::Exit {
                exit_code, error, ..
            } => {
                assert_eq!(error, None);
                assert_eq!(exit_code, Some(7));
                ended[i] = true
            }
        }
    }
    assert!(
        text[0].contains("32 90")
            && text[0].contains(&format!("codex:alpha:{path}"))
            && !text[0].contains("beta")
    );
    assert!(
        text[1].contains("24 80")
            && text[1].contains(&format!("agy:beta:{path}"))
            && !text[1].contains("alpha")
    );
    assert!(send(&state, &a, "stale").is_err());
    assert!(state.lock().live.is_empty());
}

#[test]
fn stop_and_shutdown_reap_children_even_with_blocked_input() {
    let (dir, state, path) = fixture();
    let (tx, rx) = mpsc::channel();
    for (agent, name) in [(Codex, "codex"), (Gemini, "agy")] {
        script(
            dir.path(),
            name,
            "#!/bin/sh\nprintf '%s\\n' $$\nexec /bin/sleep 30\n",
        );
        let out = tx.clone();
        let s = state
            .start(agent, path.clone(), 80, 24, move |event| {
                out.send(event).unwrap();
                Ok(())
            })
            .unwrap();
        let Event::Output { data, .. } = rx.recv_timeout(Duration::from_secs(3)).unwrap() else {
            panic!("no pid")
        };
        let pid = nix::unistd::Pid::from_raw(data.trim().parse().unwrap());
        if agent == Codex {
            state.stop(&s.session_id).unwrap();
            assert!(send(&state, &s, "stale").is_err());
            assert!(matches!(
                rx.recv_timeout(Duration::from_secs(3)),
                Ok(Event::Exit { .. })
            ));
        } else {
            let (reply, _ack) = oneshot::channel();
            state
                .lock()
                .find(&s.session_id)
                .unwrap()
                .tx
                .try_send((Action::Input("x".repeat(65536)), reply))
                .unwrap();
            state.shutdown();
        }
        assert_eq!(
            nix::sys::signal::kill(pid, None),
            Err(nix::errno::Errno::ESRCH)
        );
    }
}

#[test]
fn noisy_child_has_bounded_chunks_and_delivery_failure_closes_it() {
    let (dir, state, path) = fixture();
    script(
        dir.path(),
        "codex",
        "#!/bin/sh\nexec /usr/bin/yes fixture\n",
    );
    let (tx, rx) = mpsc::channel();
    state
        .start(Codex, path, 80, 24, move |event| {
            let fail = matches!(event, Event::Output { seq: 4, .. });
            tx.send(event).unwrap();
            if fail {
                Err("subscriber gone".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
    for seq in 1..=4 {
        let Event::Output {
            data, seq: actual, ..
        } = rx.recv_timeout(Duration::from_secs(3)).unwrap()
        else {
            panic!("expected output")
        };
        assert_eq!(seq, actual);
        assert!(!data.is_empty() && data.len() <= 8192);
    }
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)),
        Ok(Event::Exit {
            seq: 5,
            error: Some(_),
            ..
        })
    ));
    assert!(state.lock().live.is_empty());
}

#[test]
fn stale_id_cannot_control_replacement() {
    let (dir, state, path) = fixture();
    script(dir.path(), "agy", "#!/bin/sh\nexec /bin/cat\n");
    let (tx, rx) = mpsc::channel();
    let old = state
        .start(Gemini, path.clone(), 80, 24, move |event| {
            tx.send(event).unwrap();
            Ok(())
        })
        .unwrap();
    state.stop(&old.session_id).unwrap();
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)),
        Ok(Event::Exit { .. })
    ));
    let new = state.start(Gemini, path, 80, 24, |_| Ok(())).unwrap();
    assert_ne!(old.session_id, new.session_id);
    assert!(state.stop(&old.session_id).is_err());
    assert!(send(&state, &old, "stale").is_err());
    assert!(send(&state, &new, "ok\r").is_ok());
    state.cancel_all();
    assert!(send(&state, &new, "late").is_err());
    state.shutdown();
}
