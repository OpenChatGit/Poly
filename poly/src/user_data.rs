//! Writable per-user storage for packaged apps.
//!
//! A packaged macOS `.app` is started by LaunchServices with a working
//! directory of `/`, which has been read-only since Catalina, and a signed
//! bundle cannot be written through either. Relative paths from `poly.fs.*`
//! therefore resolve against the app's per-user data directory instead of the
//! process working directory, so saving a file never depends on where the OS
//! happened to start the app.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static APP_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Record the directory that relative app paths resolve against.
///
/// Only packaged apps call this; development runs leave it unset and keep
/// resolving relative paths against the working directory.
pub fn set_app_data_dir(path: PathBuf) {
    let _ = APP_DATA_DIR.set(path);
}

/// Directory that relative paths resolve against, or `None` before it is set.
pub fn app_data_dir() -> Option<&'static Path> {
    APP_DATA_DIR.get().map(PathBuf::as_path)
}

/// Resolve a path supplied by the frontend.
pub fn resolve_path(path: &str) -> PathBuf {
    resolve_path_with(app_data_dir(), path)
}

/// Resolve `path` against an optional app data root.
///
/// Absolute paths are returned unchanged, so callers can still address a
/// location the user picked explicitly. Relative paths are joined to `root`;
/// with no root configured they stay relative to the working directory.
pub fn resolve_path_with(root: Option<&Path>, path: &str) -> PathBuf {
    let raw = Path::new(path);
    match root {
        Some(root) if !raw.is_absolute() => root.join(raw),
        _ => raw.to_path_buf(),
    }
}

/// Per-user data directory for `app_name` on the current platform.
pub fn default_app_data_dir(app_name: &str) -> Option<PathBuf> {
    let base = platform_data_dir()?;
    Some(base.join(folder_name(app_name)))
}

/// Create the per-user data directory for `app_name`, returning its host path.
pub fn ensure_app_data_dir(app_name: &str) -> Result<PathBuf, String> {
    let path = default_app_data_dir(app_name)
        .ok_or("This platform has no per-user data directory.")?;
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Could not create the app data directory {}: {error}", path.display()))?;
    Ok(path)
}

fn platform_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join("Library").join("Application Support"))
    }
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join(".local").join("share"))
            })
    }
}

/// Folder-safe form of an app name. Spaces are kept because they match the
/// platform convention for application folders.
fn folder_name(app_name: &str) -> String {
    let name: String = app_name
        .trim()
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '\0' => '-',
            other => other,
        })
        .collect();
    let name = name.trim_matches('-').trim();
    if name.is_empty() {
        "Poly App".to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{folder_name, resolve_path_with};

    #[test]
    fn absolute_paths_ignore_the_app_data_root() {
        let root = std::env::temp_dir().join("poly-app-data");
        // Path absoluteness is host-dependent: a leading `/` is rooted but not
        // absolute on Windows (it has no drive prefix), so it is joined to the
        // root rather than returned as-is. Use a path that is absolute on the
        // platform running the test.
        let absolute = if cfg!(windows) {
            std::path::PathBuf::from(r"C:\Temp\poly-probe\report.txt")
        } else {
            std::path::PathBuf::from("/var/tmp/poly-probe/report.txt")
        };
        assert_eq!(
            resolve_path_with(Some(&root), &absolute.to_string_lossy()),
            absolute
        );
    }

    #[test]
    fn relative_paths_join_the_app_data_root() {
        let root = std::env::temp_dir().join("poly-app-data");
        assert_eq!(
            resolve_path_with(Some(&root), "notes.txt"),
            root.join("notes.txt")
        );
        assert_eq!(
            resolve_path_with(Some(&root), "data/settings.json"),
            root.join("data/settings.json")
        );
    }

    #[test]
    fn relative_paths_are_untouched_without_a_root() {
        assert_eq!(
            resolve_path_with(None, "notes.txt"),
            std::path::PathBuf::from("notes.txt")
        );
    }

    #[test]
    fn folder_names_cannot_escape_the_data_directory() {
        assert_eq!(folder_name("My App"), "My App");
        assert_eq!(folder_name("../evil/app"), "..-evil-app");
        assert_eq!(folder_name("   "), "Poly App");
    }
}
