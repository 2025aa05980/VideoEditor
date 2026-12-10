//! Project and settings store: local JSON files in the app-data folder,
//! written atomically (temp file + flush + rename) so a crash or power loss
//! never leaves a half-written file.

use crate::error::{AppError, ErrorCode, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const PROJECT_SCHEMA: u32 = 1;

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no parent"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("f"),
        uuid::Uuid::new_v4().simple()
    ));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

pub fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(v).map_err(|_| AppError::new(ErrorCode::Internal))?;
    atomic_write(path, &bytes).map_err(|e| AppError::from_io(&e))
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).map_err(|e| AppError::from_io(&e))?;
    if bytes.len() > 16 << 20 {
        return Err(AppError::new(ErrorCode::ProjectInvalid));
    }
    serde_json::from_slice(&bytes).map_err(|_| AppError::new(ErrorCode::ProjectInvalid))
}

/// User settings. Unknown or missing fields fall back to defaults so older
/// and newer versions can read each other's files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub last_folder: Option<PathBuf>,
    pub show_advanced: bool,
    pub strip_metadata: bool,
    pub default_quality: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            last_folder: None,
            show_advanced: false,
            strip_metadata: true,
            default_quality: "high".into(),
        }
    }
}

/// The folders Framelark uses inside the OS app-data directory.
#[derive(Debug, Clone)]
pub struct AppDirs {
    pub root: PathBuf,
}

impl AppDirs {
    pub fn new(root: PathBuf) -> Result<AppDirs> {
        let d = AppDirs { root };
        for p in [d.temp_root(), d.recovery_dir(), d.logs_dir()] {
            std::fs::create_dir_all(&p).map_err(|e| AppError::from_io(&e))?;
        }
        Ok(d)
    }
    pub fn temp_root(&self) -> PathBuf {
        self.root.join("tmp")
    }
    pub fn recovery_dir(&self) -> PathBuf {
        self.root.join("recovery")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn recovery_file(&self) -> PathBuf {
        self.recovery_dir().join("recovery.framelark.json")
    }
    pub fn journal_file(&self) -> PathBuf {
        self.root.join("jobs-in-flight.json")
    }
    pub fn session_marker(&self) -> PathBuf {
        self.root.join("session.lock")
    }

    /// Clear temp files left by earlier runs (including crashed ones).
    pub fn clean_temp(&self) -> usize {
        let mut n = 0;
        if let Ok(rd) = std::fs::read_dir(self.temp_root()) {
            for e in rd.flatten() {
                let p = e.path();
                let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
                if ok {
                    n += 1;
                }
            }
        }
        n
    }

    /// A new private folder for one job's intermediates.
    pub fn job_temp(&self, job_id: &str) -> Result<PathBuf> {
        let p = self.temp_root().join(job_id);
        std::fs::create_dir_all(&p).map_err(|e| AppError::from_io(&e))?;
        Ok(p)
    }

    pub fn load_settings(&self) -> Settings {
        read_json(&self.settings_file()).unwrap_or_default()
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        write_json(&self.settings_file(), s)
    }

    /// Mark the session as running. Returns true if the previous session did
    /// not shut down cleanly (crash, kill or power loss).
    pub fn begin_session(&self) -> bool {
        let crashed = self.session_marker().exists();
        let _ = atomic_write(&self.session_marker(), std::process::id().to_string().as_bytes());
        crashed
    }
    pub fn end_session(&self) {
        let _ = std::fs::remove_file(self.session_marker());
        self.clean_temp();
    }

    pub fn save_recovery(&self, project: &serde_json::Value) -> Result<()> {
        let wrapped = serde_json::json!({ "schema": PROJECT_SCHEMA, "project": project });
        write_json(&self.recovery_file(), &wrapped)
    }
    pub fn load_recovery(&self) -> Option<serde_json::Value> {
        let v: serde_json::Value = read_json(&self.recovery_file()).ok()?;
        if v.get("schema")?.as_u64()? as u32 > PROJECT_SCHEMA {
            return None;
        }
        v.get("project").cloned()
    }
    pub fn clear_recovery(&self) {
        let _ = std::fs::remove_file(self.recovery_file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_defaults() {
        let d = tempfile::tempdir().unwrap();
        let dirs = AppDirs::new(d.path().to_path_buf()).unwrap();
        assert_eq!(dirs.load_settings(), Settings::default());
        let mut s = Settings::default();
        s.theme = "dark".into();
        dirs.save_settings(&s).unwrap();
        assert_eq!(dirs.load_settings().theme, "dark");
        std::fs::write(dirs.settings_file(), b"{\"theme\":\"light\",\"future_field\":1}").unwrap();
        let s = dirs.load_settings();
        assert_eq!(s.theme, "light");
        assert!(s.strip_metadata);
    }

    #[test]
    fn crash_detection_and_recovery() {
        let d = tempfile::tempdir().unwrap();
        let dirs = AppDirs::new(d.path().to_path_buf()).unwrap();
        assert!(!dirs.begin_session());
        dirs.save_recovery(&serde_json::json!({"clips": [1]})).unwrap();
        std::fs::write(dirs.temp_root().join("junk"), b"x").unwrap();
        // Simulate a crash: no end_session, then start again.
        assert!(dirs.begin_session());
        assert_eq!(dirs.load_recovery().unwrap()["clips"][0], 1);
        assert_eq!(dirs.clean_temp(), 1);
        dirs.end_session();
        assert!(!dirs.begin_session());
    }

    #[test]
    fn corrupt_recovery_is_ignored() {
        let d = tempfile::tempdir().unwrap();
        let dirs = AppDirs::new(d.path().to_path_buf()).unwrap();
        std::fs::write(dirs.recovery_file(), b"{not json").unwrap();
        assert!(dirs.load_recovery().is_none());
    }
}
