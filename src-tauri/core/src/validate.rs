//! Input validation shared by every command. Nothing here touches FFmpeg.

use crate::error::{AppError, ErrorCode, Result};
use std::path::{Component, Path, PathBuf};

pub const MIN_SPEED: f64 = 0.5;
pub const MAX_SPEED: f64 = 2.0;

/// File extensions Framelark opens (F1).
pub const SOURCE_EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v", "gif"];
/// Image types allowed as overlays (F7).
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif"];

/// Characters we refuse in any path we hand to FFmpeg. Quotes, semicolons and
/// the like are harmless because we never use a shell, but control characters
/// break FFmpeg's own text formats (concat lists, progress lines) and are
/// never legitimate in a file name a person picked.
fn has_forbidden_chars(s: &str) -> bool {
    s.chars().any(|c| c == '\0' || c == '\n' || c == '\r' || (c.is_control() && c != '\t'))
}

fn ext_lower(p: &Path) -> Option<String> {
    p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase())
}

/// Basic shape checks that apply to every path: absolute, valid Unicode, no
/// control characters, no `..` components.
pub fn check_path_shape(p: &Path) -> Result<()> {
    let s = p.to_str().ok_or_else(|| AppError::with(ErrorCode::PathInvalid, "not unicode"))?;
    if s.is_empty() || has_forbidden_chars(s) {
        return Err(AppError::with(ErrorCode::PathInvalid, "control characters"));
    }
    if !p.is_absolute() {
        return Err(AppError::with(ErrorCode::PathInvalid, "not absolute"));
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(AppError::with(ErrorCode::PathInvalid, "parent directory"));
    }
    Ok(())
}

/// Validate a source video the user opened. Returns the canonical path.
pub fn validate_source(p: &Path) -> Result<PathBuf> {
    check_path_shape(p)?;
    let ext = ext_lower(p).ok_or_else(|| AppError::new(ErrorCode::UnsupportedFormat))?;
    if !SOURCE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(AppError::with(ErrorCode::UnsupportedFormat, ext));
    }
    validate_existing_file(p)
}

/// Validate an overlay image the user picked. Returns the canonical path.
pub fn validate_image(p: &Path) -> Result<PathBuf> {
    check_path_shape(p)?;
    let ext = ext_lower(p).ok_or_else(|| AppError::new(ErrorCode::UnsupportedFormat))?;
    if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(AppError::with(ErrorCode::UnsupportedFormat, ext));
    }
    validate_existing_file(p)
}

fn validate_existing_file(p: &Path) -> Result<PathBuf> {
    let meta = std::fs::metadata(p).map_err(|e| AppError::from_io(&e))?;
    if meta.is_dir() {
        return Err(AppError::with(ErrorCode::PathInvalid, "is a folder"));
    }
    if meta.len() == 0 {
        return Err(AppError::new(ErrorCode::FileEmpty));
    }
    let canon = std::fs::canonicalize(p).map_err(|e| AppError::from_io(&e))?;
    check_path_shape(&canon)?;
    Ok(strip_verbatim(canon))
}

/// On Windows `canonicalize` returns `\\?\C:\...`. FFmpeg and users both
/// prefer the plain form, so strip the prefix when it is a drive path.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(s) = p.to_str() {
            if let Some(rest) = s.strip_prefix(r"\\?\") {
                if rest.len() > 2 && rest.as_bytes()[1] == b':' {
                    return PathBuf::from(rest);
                }
            }
        }
    }
    p
}

/// Options for checking an output path.
#[derive(Debug, Clone, Default)]
pub struct OutputCheck<'a> {
    /// Canonical paths of every source used by the job.
    pub sources: &'a [PathBuf],
    /// The folder the user picked; the output must be directly inside it.
    pub allowed_folder: Option<&'a Path>,
    /// The user already confirmed replacing an existing file.
    pub overwrite_confirmed: bool,
    /// Required lowercase extension, if any.
    pub extension: Option<&'a str>,
}

/// Validate where a new file will be written. Returns the normalised path
/// (canonical parent folder + file name).
pub fn validate_output(p: &Path, opts: &OutputCheck) -> Result<PathBuf> {
    check_path_shape(p)?;
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::with(ErrorCode::PathInvalid, "no file name"))?;
    if name.starts_with('.') || name.trim().is_empty() || name.len() > 255 {
        return Err(AppError::with(ErrorCode::PathInvalid, "bad file name"));
    }
    if let Some(want) = opts.extension {
        if ext_lower(p).as_deref() != Some(want) {
            return Err(AppError::with(ErrorCode::PathInvalid, format!("extension must be .{want}")));
        }
    }
    let parent = p.parent().ok_or_else(|| AppError::new(ErrorCode::OutputFolderMissing))?;
    let parent_canon = match std::fs::canonicalize(parent) {
        Ok(c) => strip_verbatim(c),
        Err(_) => return Err(AppError::new(ErrorCode::OutputFolderMissing)),
    };
    if !parent_canon.is_dir() {
        return Err(AppError::new(ErrorCode::OutputFolderMissing));
    }
    if let Some(folder) = opts.allowed_folder {
        let folder_canon = std::fs::canonicalize(folder)
            .map(strip_verbatim)
            .map_err(|_| AppError::new(ErrorCode::PathNotAllowed))?;
        if parent_canon != folder_canon {
            return Err(AppError::new(ErrorCode::PathNotAllowed));
        }
    }
    // Can we write here at all? Find out now rather than after a long job.
    let probe = parent_canon.join(format!(".framelark-write-test-{}", uuid::Uuid::new_v4().simple()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
        }
        Err(e) if e.kind() == std::io::ErrorKind::StorageFull => return Err(AppError::new(ErrorCode::DiskFull)),
        Err(_) => return Err(AppError::new(ErrorCode::NoWritePermission)),
    }
    let out = parent_canon.join(name);
    // Never follow a symbolic link that sits where the output would go.
    if let Ok(meta) = std::fs::symlink_metadata(&out) {
        if meta.file_type().is_symlink() {
            return Err(AppError::with(ErrorCode::PathNotAllowed, "symbolic link"));
        }
        if meta.is_dir() {
            return Err(AppError::with(ErrorCode::PathInvalid, "is a folder"));
        }
        // It exists: is it one of our sources? Compare canonical paths, which
        // also catches hard-to-see aliases like different letter case on
        // case-insensitive disks.
        let out_canon = std::fs::canonicalize(&out).map(strip_verbatim).unwrap_or(out.clone());
        if opts.sources.iter().any(|s| same_file(s, &out_canon)) {
            return Err(AppError::new(ErrorCode::OutputSameAsSource));
        }
        if !opts.overwrite_confirmed {
            return Err(AppError::new(ErrorCode::OutputExists));
        }
    } else if opts.sources.iter().any(|s| same_file(s, &out)) {
        return Err(AppError::new(ErrorCode::OutputSameAsSource));
    }
    Ok(out)
}

fn same_file(a: &Path, b: &Path) -> bool {
    // Callers may hold either the plain or the \\?\ form on Windows.
    let (a, b) = (strip_verbatim(a.to_path_buf()), strip_verbatim(b.to_path_buf()));
    let (a, b) = (a.as_path(), b.as_path());
    if a == b {
        return true;
    }
    // Case-insensitive file systems (default on macOS and Windows).
    if cfg!(any(windows, target_os = "macos")) {
        if let (Some(x), Some(y)) = (a.to_str(), b.to_str()) {
            return x.to_lowercase() == y.to_lowercase();
        }
    }
    false
}

/// Speed must be 0.5–2.0 in steps of 0.1 (F6).
pub fn validate_speed(s: f64) -> Result<f64> {
    if !s.is_finite() || !(MIN_SPEED - 1e-9..=MAX_SPEED + 1e-9).contains(&s) {
        return Err(AppError::with(ErrorCode::SpeedOutOfRange, format!("{s}")));
    }
    let tenths = s * 10.0;
    if (tenths - tenths.round()).abs() > 1e-6 {
        return Err(AppError::with(ErrorCode::SpeedBadStep, format!("{s}")));
    }
    Ok(tenths.round() / 10.0)
}

/// A start/end pair in seconds.
pub fn validate_range(start: f64, end: f64, duration: f64) -> Result<()> {
    let tol = 0.001;
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start || end > duration + tol {
        return Err(AppError::new(ErrorCode::RangeInvalid));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_bounds() {
        assert_eq!(validate_speed(0.5).unwrap(), 0.5);
        assert_eq!(validate_speed(2.0).unwrap(), 2.0);
        assert_eq!(validate_speed(1.0).unwrap(), 1.0);
        assert_eq!(validate_speed(0.7).unwrap(), 0.7);
        assert_eq!(validate_speed(1.3).unwrap(), 1.3);
        assert_eq!(validate_speed(0.49).unwrap_err().code, ErrorCode::SpeedOutOfRange);
        assert_eq!(validate_speed(2.01).unwrap_err().code, ErrorCode::SpeedOutOfRange);
        assert_eq!(validate_speed(f64::NAN).unwrap_err().code, ErrorCode::SpeedOutOfRange);
        assert_eq!(validate_speed(f64::INFINITY).unwrap_err().code, ErrorCode::SpeedOutOfRange);
        assert_eq!(validate_speed(1.25).unwrap_err().code, ErrorCode::SpeedBadStep);
    }

    #[test]
    fn every_tenth_accepted() {
        for i in 5..=20 {
            let s = i as f64 * 0.1;
            assert!(validate_speed(s).is_ok(), "{s}");
        }
    }

    #[test]
    fn ranges() {
        assert!(validate_range(0.0, 1.0, 1.0).is_ok());
        assert!(validate_range(1.0, 1.0, 5.0).is_err());
        assert!(validate_range(-1.0, 1.0, 5.0).is_err());
        assert!(validate_range(0.0, 6.0, 5.0).is_err());
    }

    #[test]
    fn rejects_bad_shapes() {
        assert!(check_path_shape(Path::new("relative.mp4")).is_err());
        assert!(check_path_shape(Path::new("/tmp/a\nb.mp4")).is_err());
        assert!(check_path_shape(Path::new("/tmp/../etc/passwd")).is_err());
        #[cfg(unix)]
        assert!(check_path_shape(Path::new("/tmp/ok; rm -rf ~ $(x) `y` 'q\".mp4")).is_ok());
        #[cfg(windows)]
        {
            assert!(check_path_shape(Path::new(r"C:\tmp\ok; rm -rf ~ $(x) `y` 'q.mp4")).is_ok());
            assert!(check_path_shape(Path::new(r"C:\tmp\..\Windows\win.ini")).is_err());
        }
    }

    #[test]
    fn source_checks() {
        let d = tempfile::tempdir().unwrap();
        let empty = d.path().join("empty.mp4");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(validate_source(&empty).unwrap_err().code, ErrorCode::FileEmpty);
        let txt = d.path().join("notes.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert_eq!(validate_source(&txt).unwrap_err().code, ErrorCode::UnsupportedFormat);
        assert_eq!(validate_source(&d.path().join("missing.mp4")).unwrap_err().code, ErrorCode::FileNotFound);
        let odd = d.path().join("-i ünïcødé 名前 ; rm.mp4");
        std::fs::write(&odd, b"x").unwrap();
        assert!(validate_source(&odd).is_ok());
    }

    #[test]
    fn output_checks() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src.mp4");
        std::fs::write(&src, b"x").unwrap();
        let src = std::fs::canonicalize(&src).unwrap();
        let sources = vec![src.clone()];
        let opts = OutputCheck { sources: &sources, ..Default::default() };
        assert_eq!(validate_output(&src, &opts).unwrap_err().code, ErrorCode::OutputSameAsSource);
        // Even with overwrite confirmed, the source can never be replaced.
        let o2 = OutputCheck { sources: &sources, overwrite_confirmed: true, ..Default::default() };
        assert_eq!(validate_output(&src, &o2).unwrap_err().code, ErrorCode::OutputSameAsSource);
        let other = d.path().join("other.mp4");
        std::fs::write(&other, b"x").unwrap();
        assert_eq!(validate_output(&other, &opts).unwrap_err().code, ErrorCode::OutputExists);
        assert!(validate_output(&other, &o2).is_ok());
        assert!(validate_output(&d.path().join("new.mp4"), &opts).is_ok());
        assert_eq!(
            validate_output(&d.path().join("nofolder/new.mp4"), &opts).unwrap_err().code,
            ErrorCode::OutputFolderMissing
        );
        let elsewhere = tempfile::tempdir().unwrap();
        let o3 = OutputCheck { sources: &sources, allowed_folder: Some(elsewhere.path()), ..Default::default() };
        assert_eq!(validate_output(&d.path().join("new.mp4"), &o3).unwrap_err().code, ErrorCode::PathNotAllowed);
        let o4 = OutputCheck { sources: &sources, extension: Some("webm"), ..Default::default() };
        assert!(validate_output(&d.path().join("new.mp4"), &o4).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_output() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("target.mp4");
        std::fs::write(&target, b"x").unwrap();
        let link = d.path().join("link.mp4");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let opts = OutputCheck { overwrite_confirmed: true, ..Default::default() };
        assert_eq!(validate_output(&link, &opts).unwrap_err().code, ErrorCode::PathNotAllowed);
    }
}
