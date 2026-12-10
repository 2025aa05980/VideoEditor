//! Which files the page may use. A path gets here only when the person picked
//! it in a native dialog or dropped it on the window, or when Framelark itself
//! created it in its private temp folder.

use framelark_core::error::{AppError, ErrorCode, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Default, Debug)]
pub struct Grants {
    sources: HashSet<PathBuf>,
    images: HashSet<PathBuf>,
    output_files: HashSet<PathBuf>,
    output_folders: HashSet<PathBuf>,
}

impl Grants {
    pub fn add_source(&mut self, p: PathBuf) {
        self.sources.insert(p);
    }
    pub fn add_image(&mut self, p: PathBuf) {
        self.images.insert(p);
    }
    pub fn add_output_file(&mut self, p: PathBuf) {
        self.output_files.insert(p);
    }
    pub fn add_output_folder(&mut self, p: PathBuf) {
        self.output_folders.insert(p);
    }

    pub fn check_source(&self, p: &Path) -> Result<()> {
        let c = canon(p)?;
        if self.sources.contains(&c) {
            Ok(())
        } else {
            Err(AppError::new(ErrorCode::PathNotAllowed))
        }
    }

    /// Overlay images: picked by the person, or inside our own folders
    /// (rendered captions in temp, bundled stickers in resources).
    pub fn check_image(&self, p: &Path, own_dirs: &[PathBuf]) -> Result<()> {
        let c = canon(p)?;
        if self.images.contains(&c) {
            return Ok(());
        }
        for d in own_dirs {
            if let Ok(dc) = std::fs::canonicalize(d) {
                if c.starts_with(&dc) {
                    return Ok(());
                }
            }
        }
        Err(AppError::new(ErrorCode::PathNotAllowed))
    }

    /// The output file the save dialog returned. Returns the folder the job
    /// may write in.
    pub fn check_output_file(&self, p: &Path) -> Result<PathBuf> {
        if self.output_files.contains(p) {
            p.parent().map(Path::to_path_buf).ok_or_else(|| AppError::new(ErrorCode::PathNotAllowed))
        } else {
            Err(AppError::new(ErrorCode::PathNotAllowed))
        }
    }

    pub fn check_output_folder(&self, p: &Path) -> Result<PathBuf> {
        let c = canon(p)?;
        if self.output_folders.contains(&c) {
            Ok(c)
        } else {
            Err(AppError::new(ErrorCode::PathNotAllowed))
        }
    }
}

fn canon(p: &Path) -> Result<PathBuf> {
    framelark_core::validate::check_path_shape(p)?;
    std::fs::canonicalize(p).map_err(|e| AppError::from_io(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_granted_paths_pass() {
        let d = std::env::temp_dir().join(format!("fl-grants-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = d.join("a.mp4");
        let b = d.join("b.mp4");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();
        let mut g = Grants::default();
        g.add_source(std::fs::canonicalize(&a).unwrap());
        assert!(g.check_source(&a).is_ok());
        assert!(g.check_source(&b).is_err());
        assert!(g.check_source(Path::new("/etc/passwd")).is_err());
        assert!(g.check_image(&b, std::slice::from_ref(&d)).is_ok());
        assert!(g.check_image(&b, &[]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
