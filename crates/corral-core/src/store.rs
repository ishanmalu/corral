use crate::Db;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub struct Store {
    path: PathBuf,
}

/// Atomic write, readable only by you.
/// The temp name is unique per write, so two threads writing the same file
/// (usage refresh, a reply finishing) can't interleave into one temp file.
pub fn write_private(path: &Path, text: &str) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// A log with one JSON value per line; lines that don't fit are skipped.
pub fn read_lines<T: serde::de::DeserializeOwned>(path: &Path) -> Vec<T> {
    fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// A small JSON file; missing or unreadable gives the default.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn private(dir: &Path) {
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
}

impl Store {
    pub fn new(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
        private(dir);
        Ok(Self { path: dir.join("corral.json") })
    }

    pub fn load(&self) -> Db {
        // Only a file that isn't there means a fresh start. Anything unreadable is kept aside first.
        let text = match fs::read(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Db::default(),
            r => r.unwrap_or_default(),
        };
        match serde_json::from_slice(&text) {
            Ok(db) => db,
            Err(_) => {
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let _ = fs::rename(&self.path, self.path.with_extension(format!("json.corrupt-{stamp}")));
                Db::default()
            }
        }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn save(&self, db: &Db) -> Result<(), String> {
        let tmp = self.path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(db).map_err(|e| e.to_string())?;
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
            f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            // On disk before the rename, so a power cut can't leave an empty corral.json.
            f.sync_all().map_err(|e| e.to_string())?;
        }
        fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cant_be_read_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("corral-store-{}", crate::new_id()));
        let s = Store::new(&dir).unwrap();
        fs::write(&s.path, [0xff, 0xfe, b'{']).unwrap();
        s.load();
        assert!(!s.exists() && fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("corrupt")));
        let _ = fs::remove_dir_all(&dir);
    }
}
