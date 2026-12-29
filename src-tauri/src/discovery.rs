use crate::store::Agent;
use serde::Serialize;
use std::{env, path::PathBuf};

#[derive(Serialize)]
pub struct Status {
    agent: Agent,
    available: bool,
}

pub fn is_executable(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    { path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok() }
    #[cfg(windows)]
    { path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) }
}

pub fn executable_by_name(name: &str, paths: &[PathBuf]) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return None;
    }
    #[cfg(windows)]
    let name = if name.to_ascii_lowercase().ends_with(".exe") { name.to_owned() } else { format!("{name}.exe") };
    paths
        .iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&name))
        .find(|path| is_executable(path))
}

pub fn executable(agent: Agent, paths: &[PathBuf]) -> Option<PathBuf> {
    let name = match agent {
        Agent::Codex => "codex",
        Agent::Gemini => "agy",
    };
    executable_by_name(name, paths)
}

fn probe(paths: &[PathBuf]) -> [Status; 2] {
    [Agent::Codex, Agent::Gemini].map(|agent| Status {
        agent,
        available: cfg!(unix) && executable(agent, paths).is_some(),
    })
}

#[tauri::command]
pub async fn probe_agents() -> Result<[Status; 2], String> {
    tauri::async_runtime::spawn_blocking(|| probe(&paths()))
        .await
        .map_err(|_| "CLI discovery failed.".to_string())
}

pub fn paths() -> Vec<PathBuf> {
    let mut paths: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    // Finder launches often lack Homebrew and per-user bins on PATH.
    paths.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        paths.push(home.join(".local/bin"));
        paths.push(home.join(".npm-global/bin"));
        paths.push(home.join(".cargo/bin"));
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") { paths.push(PathBuf::from(appdata).join("npm")); }
    paths
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    #[test]
    fn discovery_skips_directories_and_non_executables() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().to_owned()];
        let file = dir.path().join("tool");
        fs::write(&file, b"not a program").unwrap();
        symlink(&file, dir.path().join("codex")).unwrap();
        fs::create_dir(dir.path().join("agy")).unwrap();
        assert_eq!(probe(&paths).map(|s| s.available), [false, false]);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(probe(&paths).map(|s| s.available), [true, false]);
        fs::remove_file(file).unwrap();
        assert_eq!(probe(&paths).map(|s| s.available), [false, false]);
    }
}
