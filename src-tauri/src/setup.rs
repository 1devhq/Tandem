//! Installer entry point for stationary standalone distributions.
use std::path::{Path, PathBuf};

fn is_setup(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.to_ascii_lowercase().ends_with("-setup"))
}

fn source(exe: &Path, appimage: Option<&Path>) -> Option<PathBuf> {
    let launch = appimage.unwrap_or(exe);
    is_setup(launch).then(|| launch.to_path_buf())
}

pub fn run_if_requested() -> Option<Result<(), String>> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(target_os = "linux")]
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| {
        p.is_absolute() && p.is_file() &&
            p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("AppImage"))
    });
    #[cfg(not(target_os = "linux"))]
    let image: Option<PathBuf> = None;
    let setup = source(&exe, image.as_deref())?;

    #[cfg(target_os = "macos")]
    {
        // Delegate installation and authorization to Apple's native Installer.
        let result = (|| {
            let pkg = setup.parent().ok_or("Missing setup directory.")?
                .join("Tandem Installer.pkg");
            if !pkg.is_file() {
                return Err("Keep tandem-setup beside Tandem Installer.pkg in the DMG.".into());
            }
            let status = std::process::Command::new("/usr/bin/open")
                .arg(&pkg).status().map_err(|e| format!("Cannot open Installer: {e}"))?;
            if !status.success() { return Err("Installer could not be opened.".into()); }
            Ok(())
        })();
        Some(result)
    }
    #[cfg(target_os = "linux")]
    { Some(linux::run(&setup, image.is_some())) }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    { let _ = setup; None }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::{fs, io::{self, IsTerminal, Write}, os::unix::fs::PermissionsExt};

    fn say(title: &str, msg: &str, error: bool) {
        eprintln!("{title}: {msg}");
        if !io::stderr().is_terminal() {
            rfd::MessageDialog::new().set_title(title).set_description(msg)
                .set_level(if error { rfd::MessageLevel::Error } else { rfd::MessageLevel::Info })
                .show();
        }
    }

    fn confirm(msg: &str) -> bool {
        if io::stdin().is_terminal() {
            eprintln!("{msg} [y/N]");
            let mut line = String::new();
            io::stdin().read_line(&mut line).is_ok() && matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
        } else {
            rfd::MessageDialog::new().set_title("Tandem Setup").set_description(msg)
                .set_buttons(rfd::MessageButtons::YesNo).show() == rfd::MessageDialogResult::Yes
        }
    }

    // Write in the target directory and rename only after a successful copy.
    fn atomic_file(path: &Path, mode: u32, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
        let parent = path.parent().ok_or_else(|| io::Error::other("Missing destination folder"))?;
        fs::create_dir_all(parent)?;
        let temp = parent.join(format!(".tandem-setup-{}", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
            write(&mut file)?;
            file.set_permissions(fs::Permissions::from_mode(mode))?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() { let _ = fs::remove_file(&temp); }
        result
    }

    fn exec_value(path: &Path) -> Result<String, String> {
        let s = path.to_str().ok_or("Installation path must be UTF-8.")?;
        if s.chars().any(char::is_control) { return Err("Invalid installation path.".into()); }
        let escaped = s.replace('\\', "\\\\\\\\").replace('"', "\\\\\"")
            .replace('$', "\\\\$").replace('\x60', "\\\\\x60").replace('%', "%%");
        Ok(format!("\"{escaped}\""))
    }

    fn install(source: &Path, data: &Path, appimage: bool) -> Result<PathBuf, String> {
        let dest = data.join("tandem-install").join(if appimage { "tandem.AppImage" } else { "tandem" });
        let desktop = data.join("applications/dev.tandem.desktop.user.desktop");
        let exec = exec_value(&dest)?;
        let entry = format!("[Desktop Entry]\nType=Application\nName=Tandem\nExec={exec}\nIcon=dev.tandem.desktop.user\nTerminal=false\nCategories=Development;\n");
        let icon = data.join("icons/hicolor/256x256/apps/dev.tandem.desktop.user.png");
        atomic_file(&dest, 0o755, |out| {
            io::copy(&mut fs::File::open(source)?, out)?;
            Ok(())
        }).map_err(|e| format!("Cannot install Tandem: {e}"))?;
        atomic_file(&icon, 0o644, |out| out.write_all(include_bytes!("../icons/icon.png")))
            .map_err(|e| format!("Cannot install the icon: {e}"))?;
        atomic_file(&desktop, 0o644, |out| out.write_all(entry.as_bytes()))
            .map_err(|e| format!("Cannot create the application launcher: {e}"))?;
        Ok(dest)
    }

    pub fn run(setup: &Path, appimage: bool) -> Result<(), String> {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())
            .ok_or("No home directory found.")?;
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let prompt = format!("Install or update Tandem for this user in {} and create an application-menu shortcut? No administrator permissions are needed.", data.display());
        if !confirm(&prompt) { return Ok(()); }
        match install(setup, &data, appimage) {
            Ok(dest) => {
                say("Tandem installed", &format!("Launch Tandem from your application menu, or run {}.", dest.display()), false);
                Ok(())
            }
            Err(error) => {
                say("Tandem installation failed", &error, true);
                Err(error)
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn installs_payload_and_app_menu_without_setup_name() {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("Tandem-setup.AppImage");
            fs::write(&source, b"test payload").unwrap();
            let data = dir.path().join("data with spaces");
            let dest = install(&source, &data, true).unwrap();
            assert_eq!(fs::read(&dest).unwrap(), b"test payload");
            assert_eq!(dest.file_name().unwrap(), "tandem.AppImage");
            assert!(!is_setup(&dest));
            let entry = fs::read_to_string(data.join("applications/dev.tandem.desktop.user.desktop")).unwrap();
            assert!(entry.contains(&format!("Exec=\"{}\"", dest.display())));
            assert!(dest.metadata().unwrap().permissions().mode() & 0o111 != 0);
            fs::write(&source, b"updated").unwrap();
            install(&source, &data, true).unwrap();
            assert_eq!(fs::read(&dest).unwrap(), b"updated");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_is_opt_in_by_release_filename() {
        let raw = Path::new("/downloads/tandem-setup");
        let image = Path::new("/downloads/Tandem-linux-x86_64-setup.AppImage");
        assert_eq!(source(raw, None), Some(raw.to_owned()));
        assert_eq!(source(Path::new("/mount/usr/bin/tandem"), Some(image)), Some(image.to_owned()));
        assert_eq!(source(Path::new("/downloads/tandem-portable"), None), None);
        assert_eq!(source(Path::new("/installed/tandem"), None), None);
    }
}
