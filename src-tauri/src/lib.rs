pub mod browser;
pub mod chat;
pub mod dev;
pub mod portable;
pub mod setup;
#[cfg(unix)]
mod pty;
#[cfg(windows)]
#[path = "pty_windows.rs"]
mod pty;
pub mod tasks;
mod terminals;
pub mod tvp;
pub use browser::BrowserManager;
pub use dev::DevRunner;
pub use terminals::Terminals;
mod discovery;
mod store;

use std::sync::Arc;
use store::{Agent, DbBackupInfo, DbIntegrityReport, Message, Store};
use tauri::State;

#[tauri::command]
async fn list_messages(store: State<'_, Arc<Store>>) -> Result<Vec<Message>, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.list())
        .await
        .map_err(|_| "History task failed.".to_string())?
}

#[tauri::command]
async fn send_message(
    store: State<'_, Arc<Store>>,
    sender: Agent,
    recipient: Agent,
    body: String,
) -> Result<Message, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.send(sender, recipient, &body))
        .await
        .map_err(|_| "Save task failed. Refresh history before retrying.".to_string())?
}

#[tauri::command]
async fn load_app_settings(store: State<'_, Arc<Store>>) -> Result<Option<String>, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.load_app_settings())
        .await
        .map_err(|_| "Settings load task failed.".to_string())?
}

#[tauri::command]
async fn save_app_settings(store: State<'_, Arc<Store>>, json: String) -> Result<(), String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.save_app_settings(&json))
        .await
        .map_err(|_| "Settings save task failed.".to_string())?
}

#[tauri::command]
async fn db_integrity_check(store: State<'_, Arc<Store>>) -> Result<DbIntegrityReport, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.integrity_check())
        .await
        .map_err(|_| "Integrity check task failed.".to_string())?
}

#[tauri::command]
async fn db_backup_create(store: State<'_, Arc<Store>>) -> Result<DbBackupInfo, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.create_backup())
        .await
        .map_err(|_| "Backup creation task failed.".to_string())?
}

#[tauri::command]
async fn db_backup_list(store: State<'_, Arc<Store>>) -> Result<Vec<DbBackupInfo>, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.list_backups())
        .await
        .map_err(|_| "Backup listing task failed.".to_string())?
}

#[tauri::command]
async fn db_backup_restore(
    store: State<'_, Arc<Store>>,
    filename: String,
) -> Result<DbIntegrityReport, String> {
    let db = Arc::clone(&store);
    tauri::async_runtime::spawn_blocking(move || db.restore_backup(&filename))
        .await
        .map_err(|_| "Backup restore task failed.".to_string())?
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemDiagnostics {
    pub pid: u32,
    pub os: &'static str,
    pub arch: &'static str,
    pub version: &'static str,
    pub db_size_bytes: u64,
    pub backup_count: usize,
    pub uptime_note: &'static str,
}

#[tauri::command]
async fn system_diagnostics(store: State<'_, Arc<Store>>) -> Result<SystemDiagnostics, String> {
    let db_path = store.db_path().to_path_buf();
    let db_size_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
    let backup_count = store.list_backups().map(|b| b.len()).unwrap_or(0);
    Ok(SystemDiagnostics {
        pid: std::process::id(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        version: env!("CARGO_PKG_VERSION"),
        db_size_bytes,
        backup_count,
        uptime_note: "Local-only diagnostics; no external telemetry sent.",
    })
}

pub fn commands<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        list_messages,
        send_message,
        load_app_settings,
        save_app_settings,
        db_integrity_check,
        db_backup_create,
        db_backup_list,
        db_backup_restore,
        system_diagnostics,
        discovery::probe_agents,
        terminals::select_workspace,
        terminals::get_workspace,
        terminals::list_sessions,
        terminals::start_session,
        terminals::write_input,
        terminals::resize_session,
        terminals::stop_session,
        chat::list_providers,
        chat::list_chats,
        chat::create_chat,
        chat::update_chat,
        chat::move_chat,
        chat::branch_chat,
        chat::preview_chat,
        chat::send_chat,
        chat::retry_chat,
        chat::cancel_chat,
        chat::reset_chat_sessions,
        tasks::list_task_board,
        tasks::create_task,
        tasks::update_task,
        tasks::delete_task,
        tasks::add_task_verification,
        tasks::reserve_file,
        tasks::renew_file_reservation,
        tasks::release_file_reservation,
        dev::dev_git_status,
        dev::dev_git_diff,
        dev::dev_git_branches,
        dev::dev_git_checkout,
        dev::dev_git_log,
        dev::dev_search_files,
        dev::dev_reveal_in_finder,
        dev::dev_open_in_editor,
        dev::list_dev_runs,
        dev::dev_run_command,
        dev::dev_cancel_command,
        tvp::list_tvp_items,
        tvp::upsert_tvp_item,
        tvp::delete_tvp_item,
        tvp::clear_tvp_plane,
        tvp::capture_screenshot,
        tvp::list_desktop_windows,
        tvp::get_tvp_overlay_state,
        tvp::toggle_tvp_overlay,
        browser::browser_status,
        browser::browser_launch,
        browser::browser_close
    ])
}

#[cfg(test)]
mod tests;

pub fn database(path: &std::path::Path) -> rusqlite::Result<Arc<Store>> {
    Store::open(path).map(Arc::new)
}
