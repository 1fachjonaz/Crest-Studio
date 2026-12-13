//! Where the scene collection lives on disk, and what happens when the
//! file is missing, broken or from a newer Crest version.

use crest_core::persist::LoadedFrom;
use crest_core::{CoreError, SceneCollection};
use std::path::{Path, PathBuf};

/// `%APPDATA%\Crest Studios` on Windows. `CREST_DATA_DIR` overrides it
/// (used for tests and screenshots).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CREST_DATA_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(windows)]
    if let Some(d) = std::env::var_os("APPDATA") {
        return PathBuf::from(d).join("Crest Studios");
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("crest-studios")
}

pub fn default_path() -> PathBuf {
    data_dir().join("scenes").join("standard.json")
}

pub struct Store {
    pub collection: SceneCollection,
    path: PathBuf,
    /// False when the file on disk must not be overwritten (newer version).
    writable: bool,
}

fn fresh() -> SceneCollection {
    SceneCollection::new("Standard", "Szene 1").expect("static names are valid")
}

impl Store {
    /// Opens the collection. The second value is a message for the user
    /// when something had to be repaired.
    pub fn open(path: PathBuf) -> (Store, Option<String>) {
        match SceneCollection::load_from(&path) {
            Ok((collection, LoadedFrom::Primary)) => (Store { collection, path, writable: true }, None),
            Ok((collection, LoadedFrom::Backup)) => (
                Store { collection, path, writable: true },
                Some("Die Szenensammlung war beschädigt. Die letzte gesicherte Version wurde geladen.".into()),
            ),
            Err(CoreError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                (Store { collection: fresh(), path, writable: true }, None)
            }
            Err(CoreError::UnsupportedVersion { .. }) => (
                Store { collection: fresh(), path, writable: false },
                Some(
                    "Diese Szenensammlung stammt aus einer neueren Crest-Version. Sie wird nicht überschrieben – Änderungen werden nicht gespeichert."
                        .into(),
                ),
            ),
            Err(e) => {
                let moved = set_aside(&path);
                let msg = match moved {
                    Some(p) => format!(
                        "Die Szenensammlung konnte nicht gelesen werden ({e}). Die Datei wurde als „{}“ aufbewahrt, es wurde eine neue angelegt.",
                        p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
                    ),
                    None => format!("Die Szenensammlung konnte nicht gelesen werden ({e}). Es wurde eine neue angelegt."),
                };
                (Store { collection: fresh(), path, writable: true }, Some(msg))
            }
        }
    }

    pub fn can_save(&self) -> bool {
        self.writable
    }

    /// `Ok(false)` = not saved because the file is read-only for this version.
    pub fn save(&self) -> crest_core::Result<bool> {
        if !self.writable {
            return Ok(false);
        }
        self.collection.save_to(&self.path)?;
        Ok(true)
    }
}

/// Renames an unreadable file so it is never overwritten.
fn set_aside(path: &Path) -> Option<PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut name = path.file_stem()?.to_os_string();
    name.push(format!(".defekt-{stamp}.json"));
    let target = path.with_file_name(name);
    std::fs::rename(path, &target).ok().map(|_| target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("crest-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_starts_fresh_without_message() {
        let (s, msg) = Store::open(dir("missing").join("standard.json"));
        assert!(msg.is_none());
        assert_eq!(s.collection.scenes().len(), 1);
        assert!(s.save().unwrap());
    }

    #[test]
    fn garbage_is_kept_aside_not_overwritten() {
        let d = dir("garbage");
        let p = d.join("standard.json");
        std::fs::write(&p, b"not json").unwrap();
        let (s, msg) = Store::open(p.clone());
        assert!(msg.unwrap().contains("defekt"));
        s.save().unwrap();
        let kept: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("defekt"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read(kept[0].path()).unwrap(), b"not json");
    }

    #[test]
    fn newer_version_is_read_only() {
        let d = dir("newer");
        let p = d.join("standard.json");
        crest_core::persist::save(
            &p,
            crest_core::persist::SCENE_COLLECTION_FORMAT,
            99,
            &fresh(),
        )
        .unwrap();
        let before = std::fs::read(&p).unwrap();
        let (s, msg) = Store::open(p.clone());
        assert!(msg.is_some());
        assert!(!s.save().unwrap());
        assert_eq!(std::fs::read(&p).unwrap(), before);
    }
}
