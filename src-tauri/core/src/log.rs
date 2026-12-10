//! A small local log with rotation. Never records file contents, file names
//! or caption text: callers pass event names and error codes only, and
//! [`redact`] strips anything that looks like a path.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MAX_BYTES: u64 = 1024 * 1024;
pub const KEEP: usize = 3;

pub struct Logger {
    dir: PathBuf,
    lock: Mutex<()>,
}

impl Logger {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Logger { dir, lock: Mutex::new(()) }
    }
    fn file(&self, i: usize) -> PathBuf {
        if i == 0 {
            self.dir.join("framelark.log")
        } else {
            self.dir.join(format!("framelark.{i}.log"))
        }
    }
    pub fn log(&self, event: &str) {
        let _g = self.lock.lock().unwrap();
        let cur = self.file(0);
        if std::fs::metadata(&cur).map(|m| m.len() >= MAX_BYTES).unwrap_or(false) {
            for i in (0..KEEP).rev() {
                let _ = std::fs::rename(self.file(i), self.file(i + 1));
            }
            let _ = std::fs::remove_file(self.file(KEEP + 1));
        }
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&cur) {
            let _ = writeln!(f, "{ts} {}", redact(event));
        }
    }
    pub fn clear(&self) {
        let _g = self.lock.lock().unwrap();
        for i in 0..=KEEP + 1 {
            let _ = std::fs::remove_file(self.file(i));
        }
    }
    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }
}

/// Remove anything path-like and cap the length.
pub fn redact(s: &str) -> String {
    let out: Vec<String> = s
        .split_whitespace()
        .map(|w| if w.contains('/') || w.contains('\\') || w.contains(':') && w.len() > 2 { "<redacted>".to_string() } else { w.to_string() })
        .collect();
    let mut j = out.join(" ");
    j.truncate(300);
    j.replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_paths() {
        assert_eq!(redact("export failed /Users/a/secret.mp4 code=disk_full"), "export failed <redacted> code=disk_full");
        assert_eq!(redact(r"open C:\Users\me\x.mov"), "open <redacted>");
    }

    #[test]
    fn rotates() {
        let d = tempfile::tempdir().unwrap();
        let l = Logger::new(d.path().to_path_buf());
        let line = "x".repeat(250);
        for _ in 0..(MAX_BYTES as usize / 200) + 50 {
            l.log(&line);
        }
        assert!(d.path().join("framelark.1.log").exists());
        l.clear();
        assert!(!d.path().join("framelark.log").exists());
    }
}
