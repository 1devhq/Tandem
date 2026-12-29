use crate::{
    discovery,
    pty::{self, Action, Pty, Request},
    store::Agent,
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex,
    },
    thread::JoinHandle,
};
use tauri::{AppHandle, Emitter, Runtime, State};
use tokio::sync::oneshot;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    session_id: String,
    agent: Agent,
    workspace: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase", untagged)]
enum Event {
    Output {
        #[serde(rename = "sessionId")]
        session_id: String,
        agent: Agent,
        seq: u64,
        data: String,
    },
    Exit {
        #[serde(rename = "sessionId")]
        session_id: String,
        agent: Agent,
        seq: u64,
        #[serde(rename = "exitCode")]
        exit_code: Option<i32>,
        error: Option<String>,
    },
}

struct Live {
    session: Session,
    tx: SyncSender<Request>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

#[derive(Default)]
struct Registry {
    workspace: Option<String>,
    live: Vec<Live>,
    closed: bool,
}
impl Registry {
    fn prune(&mut self) {
        self.live.retain(|s| !s.done.load(Ordering::Acquire))
    }
    fn find(&self, id: &str) -> Result<&Live, String> {
        self.live
            .iter()
            .find(|s| s.session.session_id == id && !s.stop.load(Ordering::Acquire))
            .ok_or_else(|| "Session is no longer active.".into())
    }
}

pub struct Terminals {
    registry: Mutex<Registry>,
    paths: Vec<PathBuf>,
}
impl Default for Terminals {
    fn default() -> Self {
        Self::new(discovery::paths())
    }
}
fn canonical(path: &Path) -> Result<String, String> {
    let dir = path
        .canonicalize()
        .map_err(|e| format!("Cannot open project: {e}"))?;
    if !dir.is_dir() {
        return Err("Select a project directory.".into());
    }
    dir.into_os_string()
        .into_string()
        .map_err(|_| "Project path must be UTF-8.".into())
}
impl Terminals {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        Self {
            registry: Mutex::default(),
            paths,
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Registry> {
        let mut reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        reg.prune();
        reg
    }
    pub fn workspace(&self) -> Option<String> {
        self.lock().workspace.clone()
    }
    pub fn select(&self, path: &Path) -> Result<String, String> {
        let workspace = canonical(path)?;
        let mut reg = self.lock();
        if !reg.live.is_empty() {
            return Err("Stop both sessions before changing projects.".into());
        }
        reg.workspace = Some(workspace.clone());
        Ok(workspace)
    }
    pub(crate) fn move_project<T>(&self, from: &str, path: &Path, f: impl FnOnce(&str) -> Result<T, String>) -> Result<T, String> {
        let workspace = canonical(path)?;
        let mut reg = self.lock();
        if reg.workspace.as_deref() != Some(from) || !reg.live.is_empty() {
            return Err("Project changed or terminals are running.".into());
        }
        let result = f(&workspace)?;
        reg.workspace = Some(workspace);
        Ok(result)
    }
    fn start(
        &self,
        agent: Agent,
        workspace: String,
        cols: u16,
        rows: u16,
        emit: impl Fn(Event) -> Result<(), String> + Send + 'static,
    ) -> Result<Session, String> {
        let size = pty::size(cols, rows)?;
        let dir = Path::new(&workspace);
        if self.lock().workspace.as_ref() != Some(&workspace) || canonical(dir)? != workspace {
            return Err("Select the current project again.".into());
        }
        let program =
            discovery::executable(agent, &self.paths).ok_or("CLI executable not found.")?;
        let mut reg = self.lock();
        if reg.closed || reg.workspace.as_ref() != Some(&workspace) {
            return Err("Project selection changed.".into());
        }
        if reg.live.iter().any(|s| s.session.agent == agent) {
            return Err("This agent already has a session.".into());
        }
        let mut child = Pty::launch(&program, dir, &self.paths, size)
            .map_err(|e| format!("Cannot launch CLI: {e}"))?;
        let session_id = uuid::Uuid::new_v4().to_string();
        let session = Session {
            session_id: session_id.clone(),
            agent,
            workspace,
        };
        let (tx, rx) = mpsc::sync_channel(32);
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (cancel, finished) = (stop.clone(), done.clone());
        let worker = std::thread::Builder::new()
            .name("terminal".into())
            .spawn(move || {
                let mut seq = 0;
                let result = child.run(rx, &cancel, |data| {
                    seq += 1;
                    emit(Event::Output {
                        session_id: session_id.clone(),
                        agent,
                        seq,
                        data,
                    })
                });
                drop(child);
                finished.store(true, Ordering::Release);
                let (exit_code, error) = match result {
                    Ok(code) => (code, None),
                    Err(e) => (None, Some(e)),
                };
                let _ = emit(Event::Exit {
                    session_id,
                    agent,
                    seq: seq + 1,
                    exit_code,
                    error,
                });
            })
            .map_err(|e| format!("Cannot start terminal worker: {e}"))?;
        reg.live.push(Live {
            session: session.clone(),
            tx,
            stop,
            done,
            worker,
        });
        Ok(session)
    }
    async fn request(&self, id: &str, action: Action) -> Result<(), String> {
        let (reply, ack) = oneshot::channel();
        self.lock()
            .find(id)?
            .tx
            .try_send((action, reply))
            .map_err(|_| "Terminal busy or disconnected.")?;
        ack.await.map_err(|_| "Session ended before completion.")?
    }
    fn stop(&self, id: &str) -> Result<(), String> {
        self.lock().find(id)?.stop.store(true, Ordering::Release);
        Ok(())
    }
    pub fn cancel_all(&self) {
        let mut reg = self.lock();
        reg.closed = true;
        for session in &reg.live {
            session.stop.store(true, Ordering::Release);
        }
    }

    pub fn shutdown(&self) {
        let sessions = {
            let mut reg = self.lock();
            reg.closed = true;
            std::mem::take(&mut reg.live)
        };
        for s in &sessions {
            s.stop.store(true, Ordering::Release)
        }
        for s in sessions {
            let _ = s.worker.join();
        }
    }
}
impl Drop for Terminals {
    fn drop(&mut self) {
        self.shutdown()
    }
}

type Managed<'a> = State<'a, Arc<Terminals>>;

#[tauri::command]
pub async fn select_workspace(
    terminals: Managed<'_>,
    store: State<'_, Arc<crate::store::Store>>,
) -> Result<Option<String>, String> {
    if !terminals.lock().live.is_empty() {
        return Err("Stop both sessions before changing projects.".into());
    }
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title("Choose Tandem project")
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    let state = Arc::clone(&terminals);
    let db = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = state.select(folder.path())?;
        db.remember(&path)?;
        Ok::<_, String>(path)
    })
    .await
    .map_err(|_| "Project selection failed.")?
    .map(Some)
}
#[tauri::command]
pub fn get_workspace(terminals: Managed<'_>) -> Option<String> {
    terminals.lock().workspace.clone()
}
#[tauri::command]
pub fn list_sessions(terminals: Managed<'_>) -> Vec<Session> {
    terminals
        .lock()
        .live
        .iter()
        .map(|s| s.session.clone())
        .collect()
}
#[tauri::command]
pub async fn start_session<R: Runtime>(
    app: AppHandle<R>,
    terminals: Managed<'_>,
    agent: Agent,
    workspace: String,
    cols: u16,
    rows: u16,
) -> Result<Session, String> {
    let state = Arc::clone(&terminals);
    tauri::async_runtime::spawn_blocking(move || {
        state.start(agent, workspace, cols, rows, move |event| {
            let name = match event {
                Event::Output { .. } => "terminal-output",
                Event::Exit { .. } => "terminal-exit",
            };
            app.emit_to("main", name, event)
                .map_err(|_| "Terminal event delivery failed.".into())
        })
    })
    .await
    .map_err(|_| "Terminal launch failed.")?
}
#[tauri::command]
pub async fn write_input(
    terminals: Managed<'_>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    if data.len() > 65536 {
        return Err("Input exceeds 64 KiB.".into());
    }
    terminals.request(&session_id, Action::Input(data)).await
}
#[tauri::command]
pub async fn resize_session(
    terminals: Managed<'_>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    terminals
        .request(&session_id, Action::Resize(pty::size(cols, rows)?))
        .await
}
#[tauri::command]
pub fn stop_session(terminals: Managed<'_>, session_id: String) -> Result<(), String> {
    terminals.stop(&session_id)
}

#[cfg(all(test, unix))]
mod tests;
