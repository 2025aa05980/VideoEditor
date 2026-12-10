//! Typed job descriptions sent from the UI, plus the shared pieces used to
//! turn them into FFmpeg argument lists. The UI never builds command text:
//! it sends one of these structures and the planners below produce argument
//! arrays.

use crate::engine::{os, Engine, VCodec, VideoEncoder};
use crate::error::{AppError, ErrorCode, Result};
use crate::overlay::Overlay;
use crate::probe::MediaInfo;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Mp4,
    Mov,
    Mkv,
    Webm,
    Gif,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Mov => "mov",
            Format::Mkv => "mkv",
            Format::Webm => "webm",
            Format::Gif => "gif",
        }
    }
    pub fn muxer(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Mov => "mov",
            Format::Mkv => "matroska",
            Format::Webm => "webm",
            Format::Gif => "gif",
        }
    }
    /// Can this container hold this video codec without re-encoding?
    pub fn accepts_video(self, codec: &str) -> bool {
        match self {
            Format::Mp4 => matches!(codec, "h264" | "hevc" | "mpeg4" | "av1"),
            Format::Mov => matches!(codec, "h264" | "hevc" | "mpeg4" | "prores" | "mjpeg"),
            Format::Mkv => !matches!(codec, "gif" | "rawvideo" | "unknown"),
            Format::Webm => matches!(codec, "vp8" | "vp9" | "av1"),
            Format::Gif => codec == "gif",
        }
    }
    pub fn accepts_audio(self, codec: &str) -> bool {
        match self {
            Format::Mp4 => matches!(codec, "aac" | "mp3" | "alac" | "ac3" | "eac3" | "opus"),
            Format::Mov => matches!(codec, "aac" | "mp3" | "alac" | "ac3" | "pcm_s16le" | "pcm_s24le"),
            Format::Mkv => !matches!(codec, "unknown"),
            Format::Webm => matches!(codec, "opus" | "vorbis"),
            Format::Gif => false,
        }
    }
    pub fn has_audio(self) -> bool {
        self != Format::Gif
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    /// Keep quality: copy streams when possible, otherwise near-lossless.
    Original,
    High,
    Small,
}

/// What the app tells the user before (and after) every export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityStatement {
    /// "No re-encoding: identical quality"
    NoReencode,
    /// "Re-encoded at high quality: visually the same"
    HighQuality,
    /// "Re-encoded smaller: some quality loss"
    Smaller,
}

impl QualityStatement {
    pub fn english(self) -> &'static str {
        match self {
            QualityStatement::NoReencode => "No re-encoding: identical quality",
            QualityStatement::HighQuality => "Re-encoded at high quality: visually the same",
            QualityStatement::Smaller => "Re-encoded smaller: some quality loss",
        }
    }
    pub fn for_reencode(q: Quality) -> Self {
        if q == Quality::Small {
            QualityStatement::Smaller
        } else {
            QualityStatement::HighQuality
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub start: f64,
    pub end: f64,
}

impl Range {
    pub fn len(&self) -> f64 {
        self.end - self.start
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputSettings {
    pub path: PathBuf,
    pub format: Format,
    pub quality: Quality,
    /// Limit the short side of the frame (for example 720). `None` keeps the
    /// original size. Never enlarges; use the upscale tool for that.
    #[serde(default)]
    pub max_short_side: Option<u32>,
    #[serde(default = "yes")]
    pub strip_metadata: bool,
    #[serde(default)]
    pub overwrite_confirmed: bool,
    /// Advanced: override the encoder ("auto", "software").
    #[serde(default)]
    pub encoder: Option<String>,
    /// Advanced: video bitrate in kbit/s; overrides the preset.
    #[serde(default)]
    pub video_kbps: Option<u32>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeedEdit {
    pub factor: f64,
    /// Part of the (trimmed) clip to change, in source seconds. `None` means
    /// the whole clip.
    #[serde(default)]
    pub range: Option<Range>,
    /// Keep the voice sounding normal (default on).
    #[serde(default = "yes")]
    pub keep_pitch: bool,
}

/// One clip in, one file out: convert, trim, speed, overlays, resize.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportJob {
    pub source: PathBuf,
    #[serde(default)]
    pub trim: Option<Range>,
    #[serde(default)]
    pub speed: Option<SpeedEdit>,
    #[serde(default)]
    pub overlays: Vec<Overlay>,
    /// Cut on keyframes without re-encoding (fast, may start a little early).
    #[serde(default)]
    pub fast_cut: bool,
    pub output: OutputSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SplitMode {
    AtTimes { times: Vec<f64> },
    EqualParts { count: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitJob {
    pub source: PathBuf,
    #[serde(flatten)]
    pub mode: SplitMode,
    #[serde(default)]
    pub fast_cut: bool,
    pub output_folder: PathBuf,
    pub base_name: String,
    pub format: Format,
    pub quality: Quality,
    #[serde(default = "yes")]
    pub strip_metadata: bool,
    #[serde(default)]
    pub overwrite_confirmed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Add black bars so the whole picture shows.
    Letterbox,
    /// Fill the frame and cut off the edges.
    Crop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeTarget {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeJob {
    pub clips: Vec<PathBuf>,
    /// `None` = match the first clip.
    #[serde(default)]
    pub target: Option<MergeTarget>,
    pub fit: Fit,
    pub output: OutputSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpscaleTarget {
    P720,
    P1080,
    K4,
    K5,
    K8,
}

impl UpscaleTarget {
    pub const ALL: [UpscaleTarget; 5] = [UpscaleTarget::P720, UpscaleTarget::P1080, UpscaleTarget::K4, UpscaleTarget::K5, UpscaleTarget::K8];
    /// Landscape size of the target.
    pub fn size(self) -> (u32, u32) {
        match self {
            UpscaleTarget::P720 => (1280, 720),
            UpscaleTarget::P1080 => (1920, 1080),
            UpscaleTarget::K4 => (3840, 2160),
            UpscaleTarget::K5 => (5120, 2880),
            UpscaleTarget::K8 => (7680, 4320),
        }
    }
    pub fn is_very_large(self) -> bool {
        matches!(self, UpscaleTarget::K5 | UpscaleTarget::K8)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpscaleMode {
    Fast,
    Ai,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpscaleJob {
    pub source: PathBuf,
    pub target: UpscaleTarget,
    pub mode: UpscaleMode,
    pub output: OutputSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobRequest {
    Export(ExportJob),
    Split(SplitJob),
    Merge(MergeJob),
    Upscale(UpscaleJob),
}

/// What the UI shows before the user commits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobEstimate {
    pub quality: QualityStatement,
    pub estimated_bytes: u64,
    pub output_duration: f64,
    /// Plain-language warning keys ("slow_large_upscale", "gif_large", ...).
    pub warnings: Vec<String>,
    /// For fast cuts: where the cuts actually land.
    #[serde(default)]
    pub actual_cuts: Vec<f64>,
    pub output_width: u32,
    pub output_height: u32,
    pub uses_hardware: bool,
}

/// Per-run context supplied by the command layer.
#[derive(Debug, Clone)]
pub struct JobContext {
    pub job_id: String,
    /// Private temp folder for this job (inside app data).
    pub temp_dir: PathBuf,
    /// Folder the user picked for output, if the command layer enforces one.
    pub allowed_output_folder: Option<PathBuf>,
    /// Retry after a hardware encoder failed.
    pub force_software: bool,
}

// ---------- shared helpers ----------

pub fn even(x: f64) -> u32 {
    let v = x.round() as i64;
    let v = if v % 2 == 1 { v + 1 } else { v };
    v.max(2) as u32
}

/// Fit `(w, h)` so its short side is at most `max_short`, keeping aspect.
pub fn cap_short_side(w: u32, h: u32, max_short: Option<u32>) -> (u32, u32) {
    match max_short {
        Some(m) if w.min(h) > m => {
            let s = m as f64 / w.min(h) as f64;
            (even(w as f64 * s), even(h as f64 * s))
        }
        _ => (w, h),
    }
}

pub fn fmt_num(x: f64) -> String {
    let s = format!("{:.6}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Bits per pixel per frame used for size estimates and hardware bitrates.
fn bpp(q: Quality, codec: VCodec) -> f64 {
    let base = match q {
        Quality::Original => 0.16,
        Quality::High => 0.11,
        Quality::Small => 0.045,
    };
    match codec {
        VCodec::H264 => base,
        VCodec::Hevc | VCodec::Vp9 => base * 0.65,
    }
}

pub fn video_kbps(q: Quality, codec: VCodec, w: u32, h: u32, fps: f64) -> u32 {
    let fps = if fps > 0.0 { fps.min(120.0) } else { 30.0 };
    ((w as f64 * h as f64 * fps * bpp(q, codec)) / 1000.0).max(300.0) as u32
}

pub fn audio_kbps(q: Quality) -> u32 {
    match q {
        Quality::Original => 256,
        Quality::High => 192,
        Quality::Small => 128,
    }
}

/// Encoder arguments for a re-encode.
pub fn video_codec_args(enc: &VideoEncoder, q: Quality, w: u32, h: u32, fps: f64, kbps_override: Option<u32>) -> Vec<OsString> {
    let mut a: Vec<String> = vec!["-c:v".into(), enc.name.clone()];
    let kbps = kbps_override.unwrap_or_else(|| video_kbps(q, enc.codec, w, h, fps));
    let crf = |orig: u32, high: u32, small: u32| match q {
        Quality::Original => orig,
        Quality::High => high,
        Quality::Small => small,
    };
    match enc.name.as_str() {
        "libx264" => {
            a.extend(["-preset".into(), "medium".into(), "-pix_fmt".into(), "yuv420p".into()]);
            if let Some(k) = kbps_override {
                a.extend(["-b:v".into(), format!("{k}k")]);
            } else {
                a.extend(["-crf".into(), crf(16, 19, 26).to_string()]);
            }
        }
        "libx265" => {
            a.extend(["-preset".into(), "medium".into(), "-pix_fmt".into(), "yuv420p".into(), "-tag:v".into(), "hvc1".into()]);
            a.extend(["-x265-params".into(), "log-level=error".into()]);
            if let Some(k) = kbps_override {
                a.extend(["-b:v".into(), format!("{k}k")]);
            } else {
                a.extend(["-crf".into(), crf(18, 22, 28).to_string()]);
            }
        }
        "libvpx-vp9" => {
            a.extend(["-pix_fmt".into(), "yuv420p".into(), "-row-mt".into(), "1".into(), "-deadline".into(), "good".into(), "-cpu-used".into(), "4".into()]);
            if let Some(k) = kbps_override {
                a.extend(["-b:v".into(), format!("{k}k")]);
            } else {
                a.extend(["-crf".into(), crf(24, 31, 38).to_string(), "-b:v".into(), "0".into()]);
            }
        }
        _ => {
            // libopenh264, h264_mf and all hardware encoders: bitrate targeting.
            if !enc.hardware {
                a.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            a.extend([
                "-b:v".into(), format!("{kbps}k"),
                "-maxrate".into(), format!("{}k", kbps * 3 / 2),
                "-bufsize".into(), format!("{}k", kbps * 2),
            ]);
            if enc.codec == VCodec::Hevc {
                a.extend(["-tag:v".into(), "hvc1".into()]);
            }
            if enc.name.ends_with("_videotoolbox") {
                if enc.hardware {
                    a.extend(["-allow_sw".into(), "1".into()]);
                } else {
                    a.extend(["-require_sw".into(), "1".into()]);
                }
            }
            if enc.name.ends_with("_mf") {
                a.extend(["-rate_control".into(), "u_vbr".into(), "-scenario".into(), "archive".into()]);
            }
        }
    }
    a.into_iter().map(OsString::from).collect()
}

pub fn audio_codec_args(engine: &Engine, format: Format, q: Quality, channels: u32) -> Vec<OsString> {
    let mut a = match format {
        Format::Webm => {
            let enc = if engine.caps.has_libopus { "libopus" } else { "opus" };
            let k = audio_kbps(q).min(160);
            let mut v = os(&["-c:a", enc, "-b:a"]);
            v.push(format!("{k}k").into());
            if enc == "opus" {
                v.extend(os(&["-strict", "-2"]));
            }
            v
        }
        Format::Gif => return os(&["-an"]),
        _ => {
            let mut v = os(&["-c:a", "aac", "-b:a"]);
            v.push(format!("{}k", audio_kbps(q)).into());
            v
        }
    };
    if channels > 2 || channels == 0 {
        a.extend(os(&["-ac", "2"]));
    }
    a
}

/// Container-level output options: format, metadata, faststart.
pub fn container_args(format: Format, strip_metadata: bool) -> Vec<OsString> {
    let mut a = Vec::new();
    if strip_metadata {
        // Drops global metadata (GPS location, device make/model, dates) and
        // per-stream tags, and chapters.
        a.extend(os(&["-map_metadata", "-1", "-map_metadata:s:v", "-1", "-map_metadata:s:a", "-1", "-map_chapters", "-1"]));
        a.extend(os(&["-fflags", "+bitexact", "-flags:v", "+bitexact", "-flags:a", "+bitexact"]));
    } else {
        a.extend(os(&["-map_metadata", "0"]));
    }
    if matches!(format, Format::Mp4 | Format::Mov) {
        a.extend(os(&["-movflags", "+faststart"]));
    }
    a.extend(os(&["-sn", "-dn"]));
    a.push("-f".into());
    a.push(format.muxer().into());
    a
}

/// Choose the video encoder for a format, honouring the software override.
pub fn choose_encoder<'a>(engine: &'a Engine, format: Format, w: u32, h: u32, force_software: bool, pref: Option<&str>) -> Result<&'a VideoEncoder> {
    let sw_only = force_software || pref == Some("software");
    let list = &engine.caps.video_encoders;
    let wanted: &[VCodec] = match format {
        Format::Webm => &[VCodec::Vp9],
        // MKV can carry VP9, which covers 5K/8K on machines without an
        // H.264/HEVC encoder that goes that large.
        Format::Mkv => &[VCodec::H264, VCodec::Hevc, VCodec::Vp9],
        Format::Gif => return Err(AppError::new(ErrorCode::Internal)),
        _ => &[VCodec::H264, VCodec::Hevc],
    };
    let big = w > 4096 || h > 4096;
    for codec in wanted {
        if let Some(e) = list.iter().find(|e| {
            e.codec == *codec
                && (!sw_only || !e.hardware)
                && !(big && e.h264_size_limited())
        }) {
            return Ok(e);
        }
    }
    Err(AppError::with(ErrorCode::NoEncoder, format!("{format:?} {w}x{h}")))
}

/// Output size limit passed to FFmpeg with `-fs`, as a guard against a
/// hostile input that would otherwise produce a runaway file.
pub fn size_cap(estimate: u64) -> u64 {
    (estimate.saturating_mul(6)).max(2 * 1024 * 1024 * 1024)
}

/// Rough output size for re-encodes.
#[allow(clippy::too_many_arguments)]
pub fn estimate_reencode_bytes(q: Quality, codec: VCodec, w: u32, h: u32, fps: f64, secs: f64, audio: bool, kbps_override: Option<u32>) -> u64 {
    let v = kbps_override.unwrap_or_else(|| video_kbps(q, codec, w, h, fps)) as f64;
    let a = if audio { audio_kbps(q) as f64 } else { 0.0 };
    ((v + a) * 1000.0 / 8.0 * secs) as u64
}

pub fn estimate_gif_bytes(w: u32, h: u32, fps: f64, secs: f64) -> u64 {
    (w as f64 * h as f64 * fps * secs * 0.12) as u64
}

/// GIF output settings per quality preset: (max fps, max width).
pub fn gif_limits(q: Quality) -> (f64, u32) {
    match q {
        Quality::Original => (20.0, 800),
        Quality::High => (15.0, 640),
        Quality::Small => (12.0, 480),
    }
}

/// Probe-derived facts every planner needs, checked once.
pub fn require_video(info: &MediaInfo) -> Result<&crate::probe::VideoInfo> {
    info.video()
}

/// Free space on the disk holding `p`, if the OS can tell us.
pub fn free_space(p: &std::path::Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::statvfs(c.as_ptr(), &mut s) };
        if r != 0 {
            return None;
        }
        Some(s.f_bavail as u64 * s.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut free: u64 = 0;
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
        };
        if ok == 0 {
            None
        } else {
            Some(free)
        }
    }
}

/// Fail early with a clear message instead of filling the disk.
pub fn check_disk_space(folder: &std::path::Path, needed: u64) -> Result<()> {
    if let Some(free) = free_space(folder) {
        let margin = 200 * 1024 * 1024;
        if free < needed.saturating_add(margin) {
            return Err(AppError::with(ErrorCode::NotEnoughDiskSpace, format!("{}", needed / (1024 * 1024))));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_formatting_is_plain() {
        assert_eq!(fmt_num(1.5), "1.5");
        assert_eq!(fmt_num(2.0), "2");
        assert_eq!(fmt_num(0.0), "0");
        assert_eq!(fmt_num(1.0 / 3.0), "0.333333");
    }

    #[test]
    fn short_side_cap() {
        assert_eq!(cap_short_side(1920, 1080, Some(720)), (1280, 720));
        assert_eq!(cap_short_side(1080, 1920, Some(720)), (720, 1280));
        assert_eq!(cap_short_side(640, 360, Some(720)), (640, 360));
        assert_eq!(cap_short_side(1920, 1080, None), (1920, 1080));
    }

    #[test]
    fn container_rules() {
        assert!(Format::Mp4.accepts_video("h264"));
        assert!(!Format::Mp4.accepts_video("vp9"));
        assert!(Format::Webm.accepts_video("vp9"));
        assert!(!Format::Webm.accepts_audio("aac"));
        assert!(Format::Mkv.accepts_video("vp9"));
        assert!(!Format::Gif.has_audio());
    }

    #[test]
    fn job_json_shape() {
        let j = r#"{"kind":"export","source":"/a.mp4","speed":{"factor":1.5},
            "output":{"path":"/o.mp4","format":"mp4","quality":"high"}}"#;
        let r: JobRequest = serde_json::from_str(j).unwrap();
        match r {
            JobRequest::Export(e) => {
                assert!(e.output.strip_metadata, "metadata stripping is on by default");
                assert!(e.speed.unwrap().keep_pitch, "pitch is kept by default");
            }
            _ => panic!(),
        }
        let s = r#"{"kind":"split","source":"/a.mp4","mode":"equal_parts","count":3,
            "output_folder":"/o","base_name":"clip","format":"mp4","quality":"original"}"#;
        assert!(matches!(serde_json::from_str::<JobRequest>(s).unwrap(), JobRequest::Split(_)));
    }
}
