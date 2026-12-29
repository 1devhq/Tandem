// Windows native PTYs need ConPTY and process-tree lifetime management.
// Until that is implemented, do not start uncontrolled child processes.
use std::{
    io,
    path::Path,
    sync::{atomic::AtomicBool, mpsc::Receiver},
};
use tokio::sync::oneshot;
pub enum Action {
    Input(String),
    Resize((u16, u16)),
}
pub type Request = (Action, oneshot::Sender<Result<(), String>>);
pub fn size(cols: u16, rows: u16) -> Result<(u16, u16), String> {
    if !(1..=1000).contains(&cols) || !(1..=1000).contains(&rows) {
        return Err("Invalid terminal dimensions.".into());
    }
    Ok((cols, rows))
}
pub struct Pty;
impl Pty {
    pub fn launch(_: &Path, _: &Path, _: &[std::path::PathBuf], _: (u16, u16)) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows CLI terminals are not enabled yet. Use API chat.",
        ))
    }
    pub fn run(
        &mut self,
        _: Receiver<Request>,
        _: &AtomicBool,
        _: impl FnMut(String) -> Result<(), String>,
    ) -> Result<Option<i32>, String> {
        Err("Windows CLI terminals are not enabled yet.".into())
    }
}
