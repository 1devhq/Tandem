//! Run after npm run build via cargo test --features custom-protocol --test native.
//! Each phase needs a new process because macOS owns the main event loop.
mod support;
use std::{env, fs, os::unix::fs::PermissionsExt, process::Command, sync::Arc, time::Duration};
use tauri::WebviewWindowBuilder;

fn main() {
    let Some(dir) = env::var_os("TANDEM_SMOKE_TEMP") else {
        let temp = tempfile::tempdir().unwrap();
        // Test executables are resolved exclusively from this private directory.
        for name in ["codex", "agy"] {
            let path = temp.path().join(name);
            fs::write(&path, include_bytes!("fixture.sh")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        for phase in ["save", "terminals", "chat", "reopen"] {
            let result = Command::new(env::current_exe().unwrap())
                .env("TANDEM_SMOKE_TEMP", temp.path())
                .arg(phase)
                .status()
                .unwrap();
            assert!(result.success(), "{phase} failed: {result}");
            println!("Native {phase} passed");
        }
        return;
    };
    let phase = env::args().nth(1).unwrap();
    let dir = std::path::PathBuf::from(dir);
    if phase == "reopen" {
        let result = Command::new("/bin/sh")
            .current_dir(&dir)
            .arg("sample.sh")
            .output()
            .unwrap();
        assert!(result.status.success() && result.stdout == b"42\n");
    }
    let db = tandem::database(&dir.join("smoke.sqlite")).unwrap();
    let sessions = Arc::new(tandem::Terminals::new(vec![dir.clone()]));
    if phase == "save" {
        db.remember(&sessions.select(&dir).unwrap()).unwrap();
    } else {
        sessions
            .select(std::path::Path::new(&db.last_workspace().unwrap().unwrap()))
            .unwrap();
    }
    let chats = Arc::new(tandem::chat::Chats::new(Arc::new(support::Fixture)));
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        eprintln!("Timed out waiting for native webview");
        std::process::exit(2);
    });
    tandem::commands(tauri::Builder::default())
        .manage(db)
        .manage(chats.clone())
        .manage(sessions.clone())
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", Default::default())
                .visible(false)
                .on_document_title_changed(move |_, title| {
                    if title.starts_with("smoke-") {
                        chats.shutdown();
                        sessions.shutdown();
                    }
                    if title == "smoke-pass" {
                        std::process::exit(0);
                    }
                    if title.starts_with("smoke-error") {
                        eprintln!("{title}");
                        std::process::exit(1);
                    }
                })
                .on_page_load(move |window, payload| {
                    if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                        if phase == "chat" {
                            window.eval(include_str!("chat.js")).unwrap();
                            return;
                        }
                        if phase == "terminals" {
                            window.eval(include_str!("terminals.js")).unwrap();
                            return;
                        }
                        window
                            .eval(include_str!("native.js").replace(
                                "SAVE_PHASE",
                                if phase == "save" { "true" } else { "false" },
                            ))
                            .unwrap();
                    }
                })
                .build()?;
            Ok(())
        })
        .run(context)
        .unwrap();
    // Closing a window manually must not count as a successful check.
    std::process::exit(3);
}
