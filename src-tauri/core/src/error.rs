//! User-facing errors.
//!
//! Every failure that can reach the UI is an [`AppError`] with a stable
//! [`ErrorCode`]. The UI looks the code up in its translation file to show a
//! plain-language message and a hint. `detail` is an optional short,
//! non-personal value (for example a number or a codec name) that the message
//! template may include. Stack traces and raw FFmpeg output never reach the UI.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    FileNotFound,
    FileEmpty,
    FileCorrupt,
    UnsupportedFormat,
    UnsupportedCodec,
    NoVideoStream,
    PathInvalid,
    PathNotAllowed,
    OutputSameAsSource,
    OutputExists,
    OutputFolderMissing,
    NoWritePermission,
    DiskFull,
    NotEnoughDiskSpace,
    NotEnoughMemory,
    SpeedOutOfRange,
    SpeedBadStep,
    RangeInvalid,
    ZeroLengthPart,
    TooFewClips,
    UpscaleTargetNotLarger,
    UpscaleUnavailable,
    OverlayInvalid,
    Cancelled,
    TimedOut,
    Stalled,
    OutputTooLarge,
    EngineMissing,
    NoEncoder,
    EngineFailed,
    SourceChanged,
    ProjectInvalid,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppError {
    pub code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode) -> Self {
        Self { code, detail: None }
    }
    pub fn with(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self { code, detail: Some(detail.into()) }
    }
    /// English fallback text, used in logs and tests. The UI uses its
    /// translation file instead.
    pub fn english(&self) -> &'static str {
        use ErrorCode::*;
        match self.code {
            FileNotFound => "The file could not be found. It may have been moved or deleted.",
            FileEmpty => "This file is empty (0 bytes).",
            FileCorrupt => "This file looks damaged and cannot be read.",
            UnsupportedFormat => "This kind of file is not supported.",
            UnsupportedCodec => "This video uses a format Framelark cannot read.",
            NoVideoStream => "This file has no video in it.",
            PathInvalid => "That file name or location cannot be used.",
            PathNotAllowed => "Framelark is not allowed to use that location. Pick the file again.",
            OutputSameAsSource => "The new file cannot replace the original. Choose a different name.",
            OutputExists => "A file with that name already exists.",
            OutputFolderMissing => "The folder for the new file does not exist.",
            NoWritePermission => "Framelark cannot save in that folder.",
            DiskFull => "The disk is full.",
            NotEnoughDiskSpace => "There is not enough free disk space for this job.",
            NotEnoughMemory => "There is not enough memory for this job.",
            SpeedOutOfRange => "Speed must be between 0.5x and 2x.",
            SpeedBadStep => "Speed must be in steps of 0.1x.",
            RangeInvalid => "The start and end times are not valid.",
            ZeroLengthPart => "One of the parts would be empty.",
            TooFewClips => "Add at least two clips to join.",
            UpscaleTargetNotLarger => "That size is not bigger than the video already is.",
            UpscaleUnavailable => "AI upscaling is not available on this computer.",
            OverlayInvalid => "One of the overlays has a problem.",
            Cancelled => "The job was cancelled.",
            TimedOut => "The job took too long and was stopped.",
            Stalled => "The job stopped making progress and was stopped.",
            OutputTooLarge => "The new file would be too large.",
            EngineMissing => "Part of Framelark is missing. Please reinstall.",
            NoEncoder => "This computer cannot make this format at this size. Choose MKV or WebM, or a smaller size.",
            EngineFailed => "The video could not be processed.",
            SourceChanged => "The original file changed or disappeared during the job.",
            ProjectInvalid => "This project file cannot be opened.",
            Internal => "Something went wrong inside Framelark.",
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(d) => write!(f, "{:?}: {} ({})", self.code, self.english(), d),
            None => write!(f, "{:?}: {}", self.code, self.english()),
        }
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::from_io(&e)
    }
}

impl AppError {
    pub fn from_io(e: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::NotFound => AppError::new(ErrorCode::FileNotFound),
            K::PermissionDenied | K::ReadOnlyFilesystem => AppError::new(ErrorCode::NoWritePermission),
            K::StorageFull => AppError::new(ErrorCode::DiskFull),
            K::AlreadyExists => AppError::new(ErrorCode::OutputExists),
            K::OutOfMemory => AppError::new(ErrorCode::NotEnoughMemory),
            _ => AppError::with(ErrorCode::Internal, format!("{:?}", e.kind())),
        }
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

/// Map FFmpeg's stderr text to a user-facing error. Only the code is kept;
/// the raw text goes nowhere (it can contain file names).
pub fn classify_ffmpeg_stderr(stderr: &str) -> AppError {
    let s = stderr.to_ascii_lowercase();
    let has = |n: &str| s.contains(n);
    if has("no space left on device") || has("disk full") {
        AppError::new(ErrorCode::DiskFull)
    } else if has("permission denied") || has("read-only file system") || has("access is denied") {
        AppError::new(ErrorCode::NoWritePermission)
    } else if has("cannot allocate memory") || has("out of memory") || has("max_alloc") {
        AppError::new(ErrorCode::NotEnoughMemory)
    } else if has("no such file or directory") {
        AppError::new(ErrorCode::SourceChanged)
    } else if has("format not on whitelist") {
        AppError::new(ErrorCode::UnsupportedFormat)
    } else if has("decoder not found") || has("could not find codec parameters") || has("unknown codec") {
        AppError::new(ErrorCode::UnsupportedCodec)
    } else if has("invalid data found") || has("moov atom not found") || has("ebml header parsing failed")
        || has("error while decoding") || has("corrupt")
    {
        AppError::new(ErrorCode::FileCorrupt)
    } else {
        AppError::new(ErrorCode::EngineFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_failures() {
        assert_eq!(classify_ffmpeg_stderr("av_interleaved_write_frame(): No space left on device").code, ErrorCode::DiskFull);
        assert_eq!(classify_ffmpeg_stderr("x: Permission denied").code, ErrorCode::NoWritePermission);
        assert_eq!(classify_ffmpeg_stderr("moov atom not found").code, ErrorCode::FileCorrupt);
        assert_eq!(classify_ffmpeg_stderr("Format not on whitelist 'mov'").code, ErrorCode::UnsupportedFormat);
        assert_eq!(classify_ffmpeg_stderr("something odd").code, ErrorCode::EngineFailed);
    }

    #[test]
    fn serializes_as_snake_case_code() {
        let j = serde_json::to_string(&AppError::with(ErrorCode::SpeedOutOfRange, "2.5")).unwrap();
        assert_eq!(j, r#"{"code":"speed_out_of_range","detail":"2.5"}"#);
    }
}
