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
    write(path, text, false)
}

/// The same, and on disk before it takes the old file's place, so a power cut can't leave it empty.
/// Slower: for what you'd miss.
pub fn write_safe(path: &Path, text: &str) -> Result<(), String> {
    write(path, text, true)
}

fn write(path: &Path, text: &str, sync: bool) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let put = || {
        use std::io::Write;
        let mut f = fs::File::create(&tmp)?;
        let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        f.write_all(text.as_bytes())?;
        if sync {
            f.sync_all()?;
        }
        fs::rename(&tmp, path)
    };
    put().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Reads a JSON file that will be saved over. One that can't be read is set aside first, never lost.
/// Err when it's there but can't be read right now: don't save over it.
pub fn read_kept<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    let bytes = match fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        r => r.map_err(|e| format!("Can't read {}: {e}", path.display()))?,
    };
    if let Ok(v) = serde_json::from_slice(&bytes) {
        return Ok(v);
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = fs::rename(path, path.with_extension(format!("json.corrupt-{stamp}")));
    Ok(T::default())
}

/// Writes a script or settings file Corral installs, only when it differs: a full disk at launch
/// can't empty it, and a running agent never reads half of it.
pub fn install_file(path: &Path, text: &str, mode: u32) -> Result<(), String> {
    if fs::read(path).is_ok_and(|b| b == text.as_bytes()) {
        return fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string());
    }
    let tmp = path.with_extension(format!("new.{}", std::process::id()));
    let put = || {
        fs::write(&tmp, text)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
        fs::rename(&tmp, path)
    };
    put().map_err(|e: std::io::Error| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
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
    fn unreadable_files_are_set_aside() {
        let d = std::env::temp_dir().join(format!("corral-kept-{}", crate::new_id()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join("remote.json");
        assert_eq!(read_kept::<Vec<u8>>(&p).unwrap(), Vec::<u8>::new());
        write_safe(&p, "[1,2]").unwrap();
        assert_eq!(read_kept::<Vec<u8>>(&p).unwrap(), vec![1, 2]);
        fs::write(&p, "[1,").unwrap();
        assert!(read_kept::<Vec<u8>>(&p).unwrap().is_empty());
        let aside = fs::read_dir(&d).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains("corrupt")).unwrap();
        assert_eq!(fs::read_to_string(aside.path()).unwrap(), "[1,");
        // There, but can't be read now: say so, so it isn't saved over.
        fs::create_dir(&p).unwrap();
        assert!(read_kept::<Vec<u8>>(&p).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn installed_files_change_only_when_needed() {
        let d = std::env::temp_dir().join(format!("corral-inst-{}", crate::new_id()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join("hook.sh");
        install_file(&p, "one", 0o700).unwrap();
        let at = fs::metadata(&p).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        install_file(&p, "one", 0o700).unwrap();
        assert_eq!(fs::metadata(&p).unwrap().modified().unwrap(), at);
        install_file(&p, "two", 0o700).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "two");
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "nothing left behind");
        let _ = fs::remove_dir_all(&d);
    }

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
