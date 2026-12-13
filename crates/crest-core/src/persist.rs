//! Crash-safe JSON files.
//!
//! `save` writes to `<file>.tmp`, flushes it to disk, keeps the previous
//! version as `<file>.bak` and then renames the temp file into place. A crash
//! at any point leaves either the old or the new file intact. `load` falls
//! back to the `.bak` copy when the main file is missing or corrupt.

use crate::error::{CoreError, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Wrapper written around every saved document.
#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    format: String,
    version: u32,
    data: T,
}

/// Where a loaded document came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadedFrom {
    Primary,
    /// The main file was missing or broken; the backup was used.
    Backup,
}

fn with_ext(path: &Path, ext: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(ext);
    PathBuf::from(s)
}

pub fn save<T: Serialize>(path: &Path, format: &str, version: u32, data: &T) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    }
    let env = Envelope {
        format: format.to_owned(),
        version,
        data,
    };
    let bytes = serde_json::to_vec_pretty(&env).map_err(|e| CoreError::Corrupt {
        path: path.to_owned(),
        source: e,
    })?;

    let tmp = with_ext(path, ".tmp");
    {
        let mut f = File::create(&tmp).map_err(|e| CoreError::io(&tmp, e))?;
        f.write_all(&bytes).map_err(|e| CoreError::io(&tmp, e))?;
        f.sync_all().map_err(|e| CoreError::io(&tmp, e))?;
    }
    if path.exists() {
        let bak = with_ext(path, ".bak");
        // Copy (not rename) so the main file exists at every moment.
        fs::copy(path, &bak).map_err(|e| CoreError::io(&bak, e))?;
    }
    // On Windows, std's rename uses MoveFileExW with MOVEFILE_REPLACE_EXISTING.
    fs::rename(&tmp, path).map_err(|e| CoreError::io(path, e))?;
    Ok(())
}

fn read_one<T: DeserializeOwned>(path: &Path, format: &str, max_version: u32) -> Result<T> {
    let bytes = fs::read(path).map_err(|e| CoreError::io(path, e))?;
    let env: Envelope<serde_json::Value> =
        serde_json::from_slice(&bytes).map_err(|e| CoreError::Corrupt {
            path: path.to_owned(),
            source: e,
        })?;
    if env.format != format {
        return Err(CoreError::Invalid(format!(
            "{} is a \"{}\" file, expected \"{format}\"",
            path.display(),
            env.format
        )));
    }
    if env.version > max_version {
        return Err(CoreError::UnsupportedVersion {
            found: env.version,
            supported: max_version,
        });
    }
    serde_json::from_value(env.data).map_err(|e| CoreError::Corrupt {
        path: path.to_owned(),
        source: e,
    })
}

/// Loads a document, falling back to the backup copy if needed.
/// A file from a *newer* Crest version is never silently replaced by the backup.
pub fn load<T: DeserializeOwned>(
    path: &Path,
    format: &str,
    max_version: u32,
) -> Result<(T, LoadedFrom)> {
    match read_one(path, format, max_version) {
        Ok(v) => Ok((v, LoadedFrom::Primary)),
        Err(e @ CoreError::UnsupportedVersion { .. }) => Err(e),
        Err(primary) => {
            let bak = with_ext(path, ".bak");
            match read_one(&bak, format, max_version) {
                Ok(v) => Ok((v, LoadedFrom::Backup)),
                Err(_) => Err(primary),
            }
        }
    }
}

pub const SCENE_COLLECTION_FORMAT: &str = "crest-scene-collection";
pub const SCENE_COLLECTION_VERSION: u32 = 1;

impl crate::SceneCollection {
    pub fn save_to(&self, path: &Path) -> Result<()> {
        save(
            path,
            SCENE_COLLECTION_FORMAT,
            SCENE_COLLECTION_VERSION,
            self,
        )
    }

    pub fn load_from(path: &Path) -> Result<(Self, LoadedFrom)> {
        load(path, SCENE_COLLECTION_FORMAT, SCENE_COLLECTION_VERSION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Rgba, SourceKind};
    use crate::SceneCollection;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("crest-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> SceneCollection {
        let mut c = SceneCollection::new("Main", "Szene 1").unwrap();
        let s = c.active_scene();
        let src = c
            .add_source(
                "Titel",
                SourceKind::Text {
                    text: "Hallo".into(),
                    font: "Inter".into(),
                    size_px: 48,
                    color: Rgba(1, 2, 3, 255),
                },
            )
            .unwrap();
        let it = c.add_item(s, src).unwrap();
        c.item_mut(s, it).unwrap().transform.set_rotation(45.0);
        c
    }

    #[test]
    fn roundtrip() {
        let d = tmpdir("rt");
        let p = d.join("scenes").join("main.json");
        let c = sample();
        c.save_to(&p).unwrap();
        let (back, from) = SceneCollection::load_from(&p).unwrap();
        assert_eq!(back, c);
        assert_eq!(from, LoadedFrom::Primary);
        assert!(!with_ext(&p, ".tmp").exists());
    }

    #[test]
    fn corrupt_file_falls_back_to_backup() {
        let d = tmpdir("bak");
        let p = d.join("main.json");
        let c1 = sample();
        c1.save_to(&p).unwrap();
        let mut c2 = c1.clone();
        c2.add_scene("Zwei").unwrap();
        c2.save_to(&p).unwrap(); // c1 is now the backup
        fs::write(&p, b"{ half a file").unwrap(); // simulate a torn write
        let (back, from) = SceneCollection::load_from(&p).unwrap();
        assert_eq!(from, LoadedFrom::Backup);
        assert_eq!(back, c1);
    }

    #[test]
    fn newer_version_is_refused_not_replaced() {
        let d = tmpdir("ver");
        let p = d.join("main.json");
        save(&p, SCENE_COLLECTION_FORMAT, 99, &sample()).unwrap();
        assert!(matches!(
            SceneCollection::load_from(&p),
            Err(CoreError::UnsupportedVersion { found: 99, .. })
        ));
    }

    #[test]
    fn wrong_format_rejected() {
        let d = tmpdir("fmt");
        let p = d.join("x.json");
        save(&p, "something-else", 1, &1u32).unwrap();
        assert!(SceneCollection::load_from(&p).is_err());
    }
}
