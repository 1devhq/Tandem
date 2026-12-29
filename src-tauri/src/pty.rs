use nix::{
    fcntl::{fcntl, FcntlArg, FdFlag, OFlag},
    libc,
    pty::{openpty, Winsize},
    sys::signal::{killpg, Signal},
    unistd::{setsid, Pid},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::Path,
    process::{Child, Command},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

pub enum Action {
    Input(String),
    Resize(Winsize),
}
pub type Request = (Action, oneshot::Sender<Result<(), String>>);

pub fn size(cols: u16, rows: u16) -> Result<Winsize, String> {
    if !(1..=1000).contains(&cols) || !(1..=1000).contains(&rows) {
        return Err("Terminal dimensions must be between 1 and 1000.".into());
    }
    Ok(Winsize {
        ws_col: cols,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    })
}

// One owner for the child and master. No blocking read or write can delay shutdown.
pub struct Pty {
    // macOS may block child exit while a full PTY is still open. Rust drops
    // fields in declaration order, so close the master before kill/wait.
    master: File,
    process: Process,
}
struct Process {
    child: Child,
    reaped: bool,
}
impl Pty {
    pub fn launch(
        program: &Path,
        dir: &Path,
        paths: &[std::path::PathBuf],
        size: Winsize,
    ) -> io::Result<Self> {
        let pair = openpty(Some(&size), None)?;
        for fd in [&pair.master, &pair.slave] {
            fcntl(fd, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC))?;
        }
        fcntl(&pair.master, FcntlArg::F_SETFL(OFlag::O_NONBLOCK))?;
        let slave = File::from(pair.slave);
        let mut command = Command::new(program);
        command
            .current_dir(dir)
            .env("PWD", dir)
            .env("TERM", "xterm-256color")
            .env(
                "PATH",
                std::env::join_paths(paths.iter().filter(|p| p.is_absolute()))
                    .map_err(io::Error::other)?,
            )
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        // SAFETY: after fork use only async-signal-safe session/tty setup on fd 0.
        unsafe {
            command.pre_exec(|| {
                setsid()?;
                if libc::ioctl(0, libc::TIOCSCTTY.into(), 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        Ok(Self {
            master: pair.master.into(),
            process: Process {
                child,
                reaped: false,
            },
        })
    }

    fn resize(&self, size: Winsize) -> io::Result<()> {
        // SAFETY: master is live and size points to an initialized winsize.
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) } < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn run(
        &mut self,
        rx: Receiver<Request>,
        stop: &AtomicBool,
        mut output: impl FnMut(String) -> Result<(), String>,
    ) -> Result<Option<i32>, String> {
        let mut pending = Vec::new();
        let mut buffer = [0; 8192];
        let mut writing = None;
        let mut status = None;
        let mut drains = 0;
        loop {
            if stop.load(Ordering::Acquire) {
                return Ok(None);
            }
            if status.is_none() {
                status = self
                    .process
                    .child
                    .try_wait()
                    .map_err(|e| format!("Cannot check terminal: {e}"))?;
                self.process.reaped = status.is_some();
            }
            let n = match self.master.read(&mut buffer) {
                Ok(n) => n,
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.raw_os_error() == Some(libc::EIO) =>
                {
                    0
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("Terminal read failed: {e}")),
            };
            pending.extend_from_slice(&buffer[..n]);
            if let Some(exit) = status {
                drains += 1;
                if n == 0 || drains >= 32 {
                    if !pending.is_empty() {
                        output(String::from_utf8_lossy(&pending).into_owned())?
                    }
                    return Ok(exit.code());
                }
            }
            if let Some(data) = decode(&mut pending) {
                output(data)?
            }
            if status.is_some() {
                continue;
            }
            if writing.is_none() {
                match rx.try_recv() {
                    Ok((Action::Resize(size), reply)) => {
                        let _ = reply
                            .send(self.resize(size).map_err(|e| format!("Resize failed: {e}")));
                    }
                    Ok((Action::Input(data), reply)) => {
                        writing = Some((data, 0, reply, Instant::now()))
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return Ok(None),
                    _ => {}
                }
            }
            if let Some((data, offset, reply, progress)) = writing.take() {
                if progress.elapsed() >= Duration::from_secs(5) {
                    let _ = reply.send(Err(format!(
                        "Terminal stalled after {offset} bytes. Check the session before retrying."
                    )));
                    continue;
                }
                match self.master.write(&data.as_bytes()[offset..]) {
                    Ok(count) if offset + count == data.len() => {
                        let _ = reply.send(Ok(()));
                    }
                    Ok(0) => return Err("Terminal closed during input.".into()),
                    Ok(count) => writing = Some((data, offset + count, reply, Instant::now())),
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) =>
                    {
                        writing = Some((data, offset, reply, progress))
                    }
                    Err(e) => {
                        let _ = reply.send(Err(format!("Input failed: {e}")));
                    }
                }
            }
            // Limit event rate and let kernel PTY backpressure throttle noisy children.
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = killpg(Pid::from_raw(self.child.id() as i32), Signal::SIGKILL);
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

// Preserve a partial UTF-8 scalar between kernel reads.
fn decode(bytes: &mut Vec<u8>) -> Option<String> {
    let mut end = bytes.len();
    for i in (bytes.len().saturating_sub(3)..bytes.len()).rev() {
        if bytes[i] & 0xc0 != 0x80 {
            if std::str::from_utf8(&bytes[i..]).is_err_and(|e| e.error_len().is_none()) {
                end = i
            }
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    bytes.drain(..end);
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_utf8_and_terminal_escapes_survive_reads() {
        let input = "\x1b[31mTandem 📁 ✓\x1b[0m";
        for split in 0..=input.len() {
            let mut pending = input.as_bytes()[..split].to_vec();
            let first = decode(&mut pending).unwrap_or_default();
            pending.extend_from_slice(&input.as_bytes()[split..]);
            assert_eq!(first + &decode(&mut pending).unwrap_or_default(), input);
            assert!(pending.is_empty());
        }
    }
}
