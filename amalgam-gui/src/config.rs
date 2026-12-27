//! Where per-user settings live, and reading and writing them. std-only: no
//! extra dependency, and every failure is returned, never swallowed.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The per-user configuration folder for `os`, from an environment lookup.
/// Pure, so each platform's rule is testable.
pub fn config_dir_from(os: &str, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let var = |key: &str| env(key).filter(|v| !v.is_empty());
    match os {
        "windows" => var("APPDATA").map(|p| PathBuf::from(p).join("Amalgam")),
        "macos" => var("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join("Amalgam")
        }),
        _ => var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|p| p.join("amalgam")),
    }
}

pub fn config_dir() -> Option<PathBuf> {
    config_dir_from(std::env::consts::OS, |key| std::env::var(key).ok())
}

/// Reads `name` from `dir`. A missing file is `Ok(None)`, not an error.
pub fn read_text(dir: &Path, name: &str) -> Result<Option<String>, String> {
    match fs::read_to_string(dir.join(name)) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("could not read {name}: {err}")),
    }
}

pub fn write_text(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    fs::write(dir.join(name), text).map_err(|e| format!("could not write {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn each_platform_uses_its_own_convention() {
        assert_eq!(
            config_dir_from(
                "windows",
                env(&[("APPDATA", "C:\\Users\\a\\AppData\\Roaming")])
            ),
            Some(PathBuf::from("C:\\Users\\a\\AppData\\Roaming").join("Amalgam"))
        );
        assert_eq!(
            config_dir_from("macos", env(&[("HOME", "/Users/a")])),
            Some(PathBuf::from(
                "/Users/a/Library/Application Support/Amalgam"
            ))
        );
        assert_eq!(
            config_dir_from("linux", env(&[("HOME", "/home/a")])),
            Some(PathBuf::from("/home/a/.config/amalgam"))
        );
    }

    #[test]
    fn xdg_config_home_wins_on_linux_and_empty_values_are_ignored() {
        let both = env(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/home/a")]);
        assert_eq!(
            config_dir_from("linux", both),
            Some(PathBuf::from("/x/amalgam"))
        );
        let empty = env(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/a")]);
        assert_eq!(
            config_dir_from("linux", empty),
            Some(PathBuf::from("/home/a/.config/amalgam"))
        );
        assert_eq!(
            config_dir_from("linux", env(&[])),
            None,
            "no home, no folder"
        );
    }

    #[test]
    fn files_round_trip_and_a_missing_file_is_none() {
        let dir = std::env::temp_dir().join(format!("amalgam-gui-test-{}", std::process::id()));
        assert_eq!(read_text(&dir, "keys.conf"), Ok(None));
        write_text(&dir, "keys.conf", "fire = F\n").unwrap();
        assert_eq!(
            read_text(&dir, "keys.conf"),
            Ok(Some("fire = F\n".to_owned()))
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
