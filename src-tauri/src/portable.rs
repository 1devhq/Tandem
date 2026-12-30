//! Portable distributions are opt-in by filename or --portable.
//! Resolve the real launch location, not the AppImage mount or .app internals.
use std::path::{Path, PathBuf};

fn marked(path: &Path) -> bool {
    path.file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.ends_with("-portable") || name.ends_with(" portable")
        })
}

fn root(executable: &Path, appimage: Option<&Path>, explicit: bool) -> Option<PathBuf> {
    let bundle = executable.ancestors().find(|path| {
        path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
    });
    let launch = appimage.or(bundle).unwrap_or(executable);
    if explicit || marked(launch) || marked(executable) {
        Some(launch.parent()?.join("TandemData"))
    } else {
        None
    }
}

pub fn data_dir() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    #[cfg(target_os = "linux")]
    let image = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file() &&
            path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("AppImage")));
    #[cfg(not(target_os = "linux"))]
    let image: Option<PathBuf> = None;
    let explicit = std::env::args_os().skip(1).any(|arg| arg == "--portable");
    root(&executable, image.as_deref(), explicit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stationary_and_portable_binaries_have_distinct_storage() {
        let base = Path::new("downloads");
        let expected = Some(base.join("TandemData"));
        assert_eq!(root(&base.join("Tandem-linux-x86_64"), None, false), None);
        assert_eq!(root(&base.join("Tandem-linux-x86_64-portable"), None, false), expected);
        assert_eq!(root(&base.join("Tandem-windows-x86_64-portable.exe"), None, false), expected);
        assert_eq!(root(&base.join("renamed"), None, true), expected);
    }

    #[test]
    fn appimage_storage_is_beside_outer_image_not_mount() {
        let base = Path::new("downloads");
        let mounted = Path::new("tmp/mount/usr/bin/tandem");
        assert_eq!(root(mounted, Some(&base.join("Tandem-portable.AppImage")), false),
            Some(base.join("TandemData")));
        assert_eq!(root(mounted, Some(&base.join("Tandem.AppImage")), false), None);
    }

    #[test]
    fn macos_data_is_beside_app_bundle_not_inside_it() {
        let base = Path::new("downloads");
        assert_eq!(root(&base.join("Tandem Portable.app/Contents/MacOS/tandem"), None, false),
            Some(base.join("TandemData")));
        assert_eq!(root(&base.join("Tandem.app/Contents/MacOS/tandem"), None, false), None);
    }
}
