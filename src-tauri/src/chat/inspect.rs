//! Explicitly approved project inspection. No shell, writes, or symlink traversal.
use super::history::Res;
#[cfg(unix)]
use rustix::fs::{self, Dir, FileType, Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Component, Path},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectRequest {
    pub path: String,
    pub operation: InspectOperation,
    #[serde(default)]
    pub query: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectOperation {
    List,
    Read,
    Search,
}

fn allowed_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.starts_with('.')
        && !matches!(
            lower.as_str(),
            "node_modules" | "target" | "dist" | "credentials" | "secrets"
        )
        && ![
            "credential",
            "secret",
            "password",
            "token",
            "private_key",
            "id_rsa",
            "id_ed25519",
        ]
        .iter()
        .any(|x| lower.contains(x))
        && ![".pem", ".key", ".p12", ".pfx", ".sqlite", ".db", ".env"]
            .iter()
            .any(|x| lower.ends_with(x))
}

impl InspectRequest {
    #[cfg(windows)]
    pub fn run(&self, _workspace: &Path) -> Res<String> { Err("Secure project inspection is not yet available on Windows.".into()) }
    #[cfg(unix)]
    pub fn run(&self, workspace: &Path) -> Res<String> {
        if self.path.len() > 1024 {
            return Err("Path too long.".into());
        }
        super::validate_developer_workspace(workspace)?;
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let mut fd = fs::open(workspace, flags | OFlags::DIRECTORY, Mode::empty())
            .map_err(|_| "Cannot open project directory.")?;
        let p = Path::new(&self.path);
        let mut parts = p.components().peekable();
        while let Some(part) = parts.next() {
            match part {
                Component::CurDir => (),
                Component::Normal(n) if n.to_str().is_some_and(allowed_name) => {
                    let directory =
                        parts.peek().is_some() || matches!(self.operation, InspectOperation::List);
                    fd = fs::openat(
                        &fd,
                        n,
                        flags
                            | if directory {
                                OFlags::DIRECTORY
                            } else {
                                OFlags::empty()
                            },
                        Mode::empty(),
                    )
                    .map_err(|_| "Cannot open requested project path.")?;
                }
                _ => return Err("Only non-sensitive relative project paths are permitted.".into()),
            }
        }
        let stat = fs::fstat(&fd).map_err(|_| "Cannot stat project path.")?;
        let file_type = FileType::from_raw_mode(stat.st_mode);
        match self.operation {
            InspectOperation::List if file_type == FileType::Directory => {
                let mut dir = Dir::read_from(&fd).map_err(|_| "Cannot list directory.")?;
                let mut names = Vec::new();
                for entry in dir.by_ref().take(1024) {
                    let entry = entry.map_err(|_| "Cannot list directory.")?;
                    let name = entry.file_name().to_string_lossy();
                    if allowed_name(&name)
                        && matches!(
                            entry.file_type(),
                            FileType::RegularFile | FileType::Directory
                        )
                    {
                        names.push(name.into_owned());
                        if names.len() >= 256 {
                            break;
                        }
                    }
                }
                names.sort();
                serde_json::to_string(&names).map_err(|_| "Cannot encode directory listing.".into())
            }
            InspectOperation::Read | InspectOperation::Search
                if file_type == FileType::RegularFile && stat.st_nlink == 1 =>
            {
                let mut bytes = Vec::new();
                std::fs::File::from(fd)
                    .take(64 * 1024 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "Cannot read project file.")?;
                if bytes.len() > 64 * 1024 || bytes.contains(&0) {
                    return Err("Only text files up to 64 KiB are supported.".into());
                }
                let content =
                    String::from_utf8(bytes).map_err(|_| "Only UTF-8 text is supported.")?;
                let redacted = super::stream::redact_secrets(&content);
                if matches!(self.operation, InspectOperation::Search) {
                    let query = self
                        .query
                        .as_deref()
                        .filter(|q| !q.is_empty() && q.len() <= 512)
                        .ok_or("Specify a search query (1–512 bytes).")?;
                    let lines = redacted
                        .lines()
                        .enumerate()
                        .filter(|(_, line)| line.contains(query))
                        .take(80)
                        .map(|(i, line)| format!("{}: {}", i + 1, line))
                        .collect::<Vec<_>>()
                        .join("\n");
                    Ok(lines)
                } else {
                    Ok(redacted)
                }
            }
            _ => Err("Inspect only lists directories or reads regular text files.".into()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn scoped_inspection() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        std::fs::write(root.join("a.rs"), "hello").unwrap();
        std::fs::write(root.join(".env"), "private").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", root.join("link")).unwrap();
        let read = |p: &str| {
            InspectRequest {
                path: p.into(),
                operation: InspectOperation::Read,
                query: None,
            }
            .run(&root)
        };
        assert_eq!(read("a.rs").unwrap(), "hello");
        for p in ["../outside", "/etc/passwd", ".env", "link", "."] {
            assert!(read(p).is_err(), "{p}");
        }
        let listing = InspectRequest {
            path: ".".into(),
            operation: InspectOperation::List,
            query: None,
        }
        .run(&root)
        .unwrap();
        assert_eq!(listing, "[\"a.rs\"]");
    }
}
