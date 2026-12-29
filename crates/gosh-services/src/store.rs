//! Profile file IO: `desktop/store.gd` semantics over the real
//! filesystem. Atomic writes (random temp sibling, Unix `0600`,
//! rename over), corrupt files are preserved and block all saves.

use crate::ServiceResult;
use crate::timeutil::random_hex;
use gosh_core::profile::{CORRUPT_MESSAGE, PROFILE_DIR_NAME, PROFILE_FILENAME, Profile};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// A profile is settings + at most 50 small history entries; refuse
/// to read an unbounded file into memory (a replaced/grown profile
/// path must not exhaust RAM at startup).
const MAX_PROFILE_BYTES: u64 = 16 * 1024 * 1024;

fn read_capped(path: &Path) -> std::io::Result<String> {
    let mut text = String::new();
    fs::File::open(path)?
        .take(MAX_PROFILE_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_PROFILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "profile file exceeds size limit",
        ));
    }
    Ok(text)
}

/// Names a folder for the profile in place of the one of the system.
pub const PROFILE_DIR_VARIABLE: &str = "GOSH_BACKUP_PROFILE_DIR";

pub struct ProfileStore {
    path: PathBuf,
    problem: Option<String>,
    /// Whether this instance has loaded (or found absent) the
    /// on-disk profile; saving over an existing file this instance
    /// never read could destroy a corrupt-but-preserved profile.
    loaded: bool,
}

impl ProfileStore {
    /// Store at the default per-user location:
    /// `<data_dir>/gosh-github-backup-manager/gosh-github-backup-manager.json`
    /// with the same roots Godot's `user://` uses
    /// (macOS `~/Library/Application Support`, Linux
    /// `$XDG_DATA_HOME` or `~/.local/share`, Windows `%APPDATA%`).
    ///
    /// `GOSH_BACKUP_PROFILE_DIR` names another folder, for a portable
    /// copy and for running the app without touching the profile of
    /// the person at the computer. It has to be an absolute path;
    /// anything else is ignored, so that a typing error cannot put the
    /// saved token into the working directory.
    pub fn default_location() -> Self {
        if let Some(folder) = std::env::var_os(PROFILE_DIR_VARIABLE).map(PathBuf::from) {
            if folder.is_absolute() {
                return Self::at(folder.join(PROFILE_FILENAME));
            }
            if !folder.as_os_str().is_empty() {
                log::warn!("{PROFILE_DIR_VARIABLE} is not an absolute path and is ignored.");
            }
        }
        // dirs::data_dir is None only without any home directory;
        // fall back to the temp dir rather than dropping the
        // token-bearing profile into the working directory.
        let base = dirs::data_dir().unwrap_or_else(std::env::temp_dir);
        Self::at(base.join(PROFILE_DIR_NAME).join(PROFILE_FILENAME))
    }

    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            problem: None,
            loaded: false,
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// Non-empty when the on-disk profile could not be read; while set,
    /// `save` is refused (store.gd `problem`).
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Loads the profile. A missing file yields a fresh profile; a
    /// corrupt one yields a fresh profile plus `problem` set, with the
    /// file left byte-for-byte untouched.
    pub fn load(&mut self) -> Profile {
        self.loaded = true;
        match read_capped(&self.path) {
            Ok(text) => match Profile::parse(&text) {
                Ok(profile) => {
                    self.problem = None;
                    profile
                }
                Err(_) => {
                    self.problem = Some(CORRUPT_MESSAGE.to_string());
                    Profile::fresh()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.problem = None;
                Profile::fresh()
            }
            Err(e) => {
                // Unreadable for another reason: treat like corruption
                // so we never overwrite data we could not read.
                log::warn!("Could not read profile {}: {e}", self.path.display());
                self.problem = Some(CORRUPT_MESSAGE.to_string());
                Profile::fresh()
            }
        }
    }

    pub fn save(&self, profile: &Profile) -> ServiceResult<()> {
        if self.problem.is_some() {
            return Err("File corrupted".to_string());
        }
        if !self.loaded && self.path.exists() {
            return Err("Profile was not loaded by this instance.".to_string());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create profile folder: {e}"))?;
        }
        let temp = {
            let mut name = self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| PROFILE_FILENAME.to_string());
            name.push('.');
            name.push_str(&random_hex(12));
            self.path.with_file_name(name)
        };
        let write_result = (|| -> std::io::Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            file.write_all(profile.to_json().as_bytes())?;
            file.flush()?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)?;
            // Flush the parent directory so the rename itself
            // survives a crash (best-effort where unsupported).
            if let Some(parent) = self.path.parent()
                && let Ok(dir) = fs::File::open(parent)
            {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        match write_result {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = fs::remove_file(&temp);
                Err(e.to_string())
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use gosh_core::profile::HISTORY_LIMIT;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gosh-store-test-{name}-{}-{}",
            std::process::id(),
            random_hex(4)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fresh_then_round_trip() {
        let dir = test_dir("roundtrip");
        let path = dir.join(PROFILE_FILENAME);
        let mut store = ProfileStore::at(path.clone());
        let mut profile = store.load();
        assert_eq!(store.problem(), None);
        assert_eq!(profile.token(), None);

        profile.set_token(Some("secret-token".into()));
        profile.settings.theme = "light".into();
        store.save(&profile).unwrap();

        let mut reopened = ProfileStore::at(path);
        let loaded = reopened.load();
        assert_eq!(loaded.token(), Some("secret-token"));
        assert_eq!(loaded.settings.theme, "light");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_preserved_and_saves_refused() {
        let dir = test_dir("corrupt");
        let path = dir.join(PROFILE_FILENAME);
        fs::write(&path, "{broken").unwrap();
        let mut store = ProfileStore::at(path.clone());
        let profile = store.load();
        assert_eq!(store.problem(), Some(CORRUPT_MESSAGE));
        assert!(store.save(&profile).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn saved_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir("perms");
        let path = dir.join(PROFILE_FILENAME);
        let store = ProfileStore::at(path.clone());
        store.save(&Profile::fresh()).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_survives_save_load() {
        let dir = test_dir("history");
        let path = dir.join(PROFILE_FILENAME);
        let mut store = ProfileStore::at(path.clone());
        let mut profile = store.load();
        for i in 0..(HISTORY_LIMIT + 5) {
            profile.push_history(gosh_core::profile::HistoryEntry::new(
                i.to_string(),
                "2026-01-01T00:00:00Z".into(),
                1,
                0,
                10,
                "/x".into(),
                "complete",
                vec![],
                &gosh_core::profile::StoredOptions::default(),
            ));
        }
        store.save(&profile).unwrap();
        let mut reopened = ProfileStore::at(path);
        let loaded = reopened.load();
        assert_eq!(loaded.backup_history.len(), HISTORY_LIMIT);
        assert_eq!(
            loaded.backup_history[0].id(),
            (HISTORY_LIMIT + 4).to_string()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
