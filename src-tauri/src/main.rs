#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use tauri::Manager;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "peer-mcp") {
        if let Err(error) = tandem::chat::peer_mcp(&args[1..]) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().is_some_and(|a| a == "invoke") {
        match tandem::chat::invoke_command(&args[1..]) {
            Ok(reply) => println!("{reply}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(result) = tandem::setup::run_if_requested() {
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    tandem::chat::api::initialize();
    let portable = tandem::portable::data_dir();
    let mut context = tauri::generate_context!();
    if portable.is_some() {
        // Construct the main webview after its portable data path is ready.
        for window in &mut context.config_mut().app.windows {
            window.create = false;
        }
    }
    let terminals = std::sync::Arc::new(tandem::Terminals::default());
    let browser = std::sync::Arc::new(tandem::BrowserManager::default());
    let chats = std::sync::Arc::new(tandem::chat::Chats::with_browser(browser.clone()));
    let dev_runner = std::sync::Arc::new(tandem::DevRunner::default());
    tandem::commands(tauri::Builder::default())
        .manage(terminals.clone())
        .manage(browser.clone())
        .manage(chats.clone())
        .manage(dev_runner.clone())
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window
                    .state::<std::sync::Arc<tandem::chat::Chats>>()
                    .cancel_all();
                window
                    .state::<std::sync::Arc<tandem::Terminals>>()
                    .cancel_all();
                window
                    .state::<std::sync::Arc<tandem::DevRunner>>()
                    .cancel_all();
            }
        })
        .setup(move |app| {
            let dir = match &portable {
                Some(path) => path.clone(),
                None => app.path().app_data_dir()?,
            };
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            builder.mode(0o700);
            builder.create(&dir)?;
            app.state::<std::sync::Arc<tandem::BrowserManager>>()
                .set_profile_dir(dir.join("chrome-profile"));
            let db = tandem::database(&dir.join("handoffs.sqlite3"))?;
            if let Ok(Some(path)) = db.last_workspace() {
                let _ = app
                    .state::<std::sync::Arc<tandem::Terminals>>()
                    .select(std::path::Path::new(&path));
            }
            app.manage(db);
            if portable.is_some() {
                for config in &app.config().app.windows {
                    let window = tauri::WebviewWindowBuilder::from_config(app.handle(), config)?;
                    #[cfg(not(target_os = "macos"))]
                    let window = window.data_directory(dir.join("webview"));
                    #[cfg(target_os = "macos")]
                    let window = window.incognito(true);
                    window.build()?;
                }
            }
            Ok(())
        })
        .build(context)
        .expect("Unable to start Tandem")
        .run(move |_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                dev_runner.cancel_all();
                chats.shutdown();
                browser.shutdown();
                terminals.shutdown()
            }
        });
}
