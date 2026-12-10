//! Locating the bundled FFmpeg/ffprobe/upscaler binaries and finding out what
//! they can do on this machine (which hardware encoders actually work).

use crate::error::{AppError, ErrorCode, Result};
use crate::process::run_capture;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VCodec {
    H264,
    Hevc,
    Vp9,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoEncoder {
    pub name: String,
    pub codec: VCodec,
    pub hardware: bool,
}

impl VideoEncoder {
    /// H.264 encoders that refuse frames wider or taller than 4096 pixels
    /// (every hardware one, OpenH264, Media Foundation, Apple software).
    /// Only libx264 goes larger.
    pub fn h264_size_limited(&self) -> bool {
        self.codec == VCodec::H264 && (self.hardware || matches!(self.name.as_str(), "libopenh264" | "h264_mf" | "h264_videotoolbox"))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Capabilities {
    /// Encoders in order of preference that passed a real test encode.
    pub video_encoders: Vec<VideoEncoder>,
    pub has_libopus: bool,
    pub ffmpeg_version: String,
    pub upscaler_available: bool,
}

#[derive(Debug, Clone)]
pub struct Engine {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// realesrgan-ncnn-vulkan binary, if bundled.
    pub upscaler: Option<PathBuf>,
    /// Folder that holds the upscaler's model files.
    pub models_dir: Option<PathBuf>,
    pub caps: Capabilities,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Hardware encoders to try, best first, per platform. Software encoders are
/// always appended as the fallback.
fn candidates() -> Vec<VideoEncoder> {
    let hw = |n: &str, c| VideoEncoder { name: n.into(), codec: c, hardware: true };
    let sw = |n: &str, c| VideoEncoder { name: n.into(), codec: c, hardware: false };
    let mut v = Vec::new();
    if cfg!(target_os = "macos") {
        v.push(hw("h264_videotoolbox", VCodec::H264));
        v.push(hw("hevc_videotoolbox", VCodec::Hevc));
    } else if cfg!(windows) {
        for (h, e) in [("h264_nvenc", "hevc_nvenc"), ("h264_qsv", "hevc_qsv"), ("h264_amf", "hevc_amf")] {
            v.push(hw(h, VCodec::H264));
            v.push(hw(e, VCodec::Hevc));
        }
    }
    // Software fallbacks. libx264/libx265 exist only in GPL builds;
    // libopenh264 is the LGPL-compatible H.264 fallback.
    v.push(sw("libx264", VCodec::H264));
    v.push(sw("libopenh264", VCodec::H264));
    // Apple's software H.264/HEVC encoders, reached through VideoToolbox with
    // -require_sw. They are the software path of the macOS LGPL build.
    if cfg!(target_os = "macos") {
        v.push(sw("h264_videotoolbox", VCodec::H264));
        v.push(sw("hevc_videotoolbox", VCodec::Hevc));
    }
    // Windows Media Foundation H.264 (ships with Windows 10, LGPL-safe; it is
    // what the Windows LGPL build uses when no GPU encoder is present).
    if cfg!(windows) {
        v.push(sw("h264_mf", VCodec::H264));
    }
    v.push(sw("libx265", VCodec::Hevc));
    v.push(sw("libvpx-vp9", VCodec::Vp9));
    v
}

impl Engine {
    /// Find binaries. Looks next to the running executable first (where the
    /// installer puts the sidecars), then in `resource_dir`. Environment
    /// overrides exist only for development and tests.
    pub fn locate(resource_dir: Option<&Path>) -> Result<Engine> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("FRAMELARK_MEDIA_DIR") {
            dirs.push(PathBuf::from(p));
        }
        if let Ok(cur) = std::env::current_exe() {
            if let Some(d) = cur.parent() {
                dirs.push(d.to_path_buf());
            }
        }
        if let Some(r) = resource_dir {
            dirs.push(r.to_path_buf());
            dirs.push(r.join("media"));
        }
        let find = |name: &str| -> Option<PathBuf> {
            dirs.iter().map(|d| d.join(exe(name))).find(|p| p.is_file())
        };
        let ffmpeg = find("ffmpeg").or_else(|| dev_path_fallback("ffmpeg"));
        let ffprobe = find("ffprobe").or_else(|| dev_path_fallback("ffprobe"));
        let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg, ffprobe) else {
            return Err(AppError::new(ErrorCode::EngineMissing));
        };
        let upscaler = find("realesrgan-ncnn-vulkan");
        let models_dir = dirs
            .iter()
            .flat_map(|d| [d.join("models"), d.join("media").join("models")])
            .find(|p| p.join("realesr-animevideov3-x2.param").is_file() || p.join("realesrgan-x4plus.param").is_file());
        Ok(Engine { ffmpeg, ffprobe, upscaler, models_dir, caps: Capabilities::default() })
    }

    /// Probe which encoders really work here. Hardware encoders are often
    /// compiled in but unusable (no GPU, old driver), so each one gets a
    /// one-frame test encode.
    pub fn detect_capabilities(&mut self) -> Result<()> {
        let listed = run_capture(
            &self.ffmpeg,
            &os(&["-hide_banner", "-encoders"]),
            Duration::from_secs(15),
            1 << 20,
        )?;
        let text = String::from_utf8_lossy(&listed.stdout).into_owned();
        let compiled = |name: &str| text.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
        let mut working = Vec::new();
        for enc in candidates() {
            if !compiled(&enc.name) {
                continue;
            }
            if self.test_encode(&enc.name) {
                working.push(enc);
            }
        }
        let ver = run_capture(&self.ffmpeg, &os(&["-hide_banner", "-version"]), Duration::from_secs(10), 4096)?;
        self.caps = Capabilities {
            video_encoders: working,
            has_libopus: compiled("libopus"),
            ffmpeg_version: String::from_utf8_lossy(&ver.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .replace("ffmpeg version ", "")
                .split(' ')
                .next()
                .unwrap_or("")
                .to_string(),
            upscaler_available: self.upscaler.is_some() && self.models_dir.is_some(),
        };
        Ok(())
    }

    fn test_encode(&self, encoder: &str) -> bool {
        let args = os(&[
            "-hide_banner", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=256x256:r=30:d=0.2",
            "-frames:v", "3", "-pix_fmt", "yuv420p", "-c:v", encoder, "-f", "null", "-",
        ]);
        matches!(run_capture(&self.ffmpeg, &args, Duration::from_secs(20), 0), Ok(c) if c.status_ok)
    }

    /// Best working encoder for a codec. For frames wider than 4096 pixels,
    /// most hardware H.264 encoders refuse, so callers pass `width`.
    pub fn pick_encoder(&self, codec: VCodec, width: u32, height: u32) -> Option<&VideoEncoder> {
        let big = width > 4096 || height > 4096;
        self.caps.video_encoders.iter().find(|e| {
            e.codec == codec && !(big && e.h264_size_limited())
        })
    }

    /// Encoder for MP4/MOV/MKV output: H.264, or HEVC when the frame is too
    /// big for any working H.264 encoder.
    pub fn pick_mp4_encoder(&self, width: u32, height: u32) -> Result<&VideoEncoder> {
        self.pick_encoder(VCodec::H264, width, height)
            .or_else(|| self.pick_encoder(VCodec::Hevc, width, height))
            .ok_or_else(|| AppError::with(ErrorCode::EngineMissing, "no h264/hevc encoder"))
    }

    pub fn software_fallback(&self, failed: &VideoEncoder) -> Option<&VideoEncoder> {
        self.caps.video_encoders.iter().find(|e| !e.hardware && (e.codec == failed.codec || e.codec == VCodec::H264) && e.codec != VCodec::Vp9)
    }
}

/// Only in debug builds and tests: allow binaries from PATH so developers do
/// not need the bundled sidecars. Release builds never search PATH.
fn dev_path_fallback(name: &str) -> Option<PathBuf> {
    if !cfg!(debug_assertions) && std::env::var_os("FRAMELARK_ALLOW_PATH_ENGINE").is_none() {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(exe(name))).find(|p| p.is_file())
}

pub fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Which kind of file an input is, so we can restrict FFmpeg to the right
/// demuxers. This stops a file that pretends to be a video (for example a
/// playlist that points at other files) from being parsed as something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Video,
    Png,
    Jpeg,
    Gif,
    /// Our own concat list in the private temp folder.
    ConcatList,
}

pub const VIDEO_DEMUXERS: &str = "mov,matroska,avi,gif";

/// `file:` URL for a path. Using the explicit protocol means a path can never
/// be read as an option or as another protocol.
pub fn file_url(p: &Path) -> OsString {
    let mut s = OsString::from("file:");
    s.push(p.as_os_str());
    s
}

/// Arguments that open one input safely.
pub fn input_args(path: &Path, kind: InputKind) -> Vec<OsString> {
    let mut a: Vec<OsString> = os(&["-protocol_whitelist", "file"]);
    match kind {
        InputKind::Video => a.extend(os(&["-format_whitelist", VIDEO_DEMUXERS])),
        InputKind::Png => a.extend(os(&["-f", "png_pipe"])),
        InputKind::Jpeg => a.extend(os(&["-f", "jpeg_pipe"])),
        InputKind::Gif => a.extend(os(&["-f", "gif", "-ignore_loop", "0"])),
        InputKind::ConcatList => {
            a = os(&["-protocol_whitelist", "file", "-f", "concat", "-safe", "0"]);
        }
    }
    a.push("-i".into());
    a.push(file_url(path));
    a
}

pub fn image_kind(path: &Path) -> InputKind {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("jpg") | Some("jpeg") => InputKind::Jpeg,
        Some("gif") => InputKind::Gif,
        _ => InputKind::Png,
    }
}
