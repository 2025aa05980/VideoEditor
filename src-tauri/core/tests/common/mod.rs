//! Shared helpers for the media integration tests. Fixtures are tiny clips
//! generated with FFmpeg's test sources, so nothing large or licensed lives
//! in the repository.
#![allow(dead_code)]

use framelark_core::engine::Engine;
use framelark_core::error::Result;
use framelark_core::jobs::*;
use framelark_core::runner::{CancelToken, Progress};
use framelark_core::{execute, JobResult};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| {
        let mut e = Engine::locate(None).expect("ffmpeg/ffprobe not found: install FFmpeg or set FRAMELARK_MEDIA_DIR");
        e.detect_capabilities().expect("capability detection");
        e
    })
}

/// FFmpeg used to *make* fixtures. Fixtures use libx264, which the LGPL
/// release build does not have, so the release smoke run points
/// FRAMELARK_FIXTURE_FFMPEG at a full development FFmpeg while the engine
/// under test (FRAMELARK_MEDIA_DIR) is the shipped LGPL build.
pub fn fixture_ffmpeg() -> PathBuf {
    std::env::var_os("FRAMELARK_FIXTURE_FFMPEG").map(PathBuf::from).unwrap_or_else(|| engine().ffmpeg.clone())
}

pub fn ffmpeg(args: &[&str]) {
    let st = Command::new(fixture_ffmpeg()).args(["-hide_banner", "-v", "error", "-y"]).args(args).status().unwrap();
    assert!(st.success(), "ffmpeg failed: {args:?}");
}

pub fn ffprobe_json(p: &Path) -> serde_json::Value {
    let o = Command::new(&engine().ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(p)
        .output()
        .unwrap();
    serde_json::from_slice(&o.stdout).unwrap()
}

/// Duration of a stream type ("video"/"audio") measured from its packets.
pub fn stream_duration(p: &Path, kind: &str) -> f64 {
    let sel = if kind == "video" { "v:0" } else { "a:0" };
    let o = Command::new(&engine().ffprobe)
        .args(["-v", "error", "-select_streams", sel, "-show_entries", "packet=pts_time,duration_time", "-of", "csv=p=0"])
        .arg(p)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    let mut first = f64::MAX;
    let mut last_end: f64 = 0.0;
    for l in text.lines() {
        let mut it = l.split(',');
        let (Some(a), Some(b)) = (it.next(), it.next()) else { continue };
        let (Ok(t), d) = (a.trim().parse::<f64>(), b.trim().parse::<f64>().unwrap_or(0.0)) else { continue };
        first = first.min(t);
        last_end = last_end.max(t + d);
    }
    if first == f64::MAX {
        0.0
    } else {
        last_end - first.max(0.0)
    }
}

pub fn format_duration(p: &Path) -> f64 {
    ffprobe_json(p)["format"]["duration"].as_str().unwrap().parse().unwrap()
}

pub fn video_size(p: &Path) -> (u64, u64) {
    let j = ffprobe_json(p);
    let s = j["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap().clone();
    (s["width"].as_u64().unwrap(), s["height"].as_u64().unwrap())
}

pub fn has_audio(p: &Path) -> bool {
    ffprobe_json(p)["streams"].as_array().unwrap().iter().any(|s| s["codec_type"] == "audio")
}

/// MD5 of the video stream's packets (bit-identical check for stream copy).
pub fn video_stream_md5(p: &Path) -> String {
    let o = Command::new(&engine().ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(p)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "streamhash", "-hash", "md5", "-"])
        .output()
        .unwrap();
    let h = String::from_utf8_lossy(&o.stdout).trim().split(',').next_back().unwrap_or("").to_string();
    assert!(h.len() >= 32, "no stream hash for {}", p.display());
    h
}

/// Fingerprint of a whole file's bytes (to prove a source was not modified).
pub fn file_md5(p: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let bytes = std::fs::read(p).unwrap();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{}-{:x}", bytes.len(), h.finish())
}

/// SSIM between two videos (All value).
pub fn ssim(a: &Path, b: &Path) -> f64 {
    let (w, h) = video_size(a);
    let o = Command::new(&engine().ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(a)
        .arg("-i")
        .arg(b)
        .args(["-lavfi", &format!("[1:v]scale={w}:{h},format=yuv420p[y];[0:v]format=yuv420p[x];[x][y]ssim")])
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    let e = String::from_utf8_lossy(&o.stderr);
    let i = e.rfind("All:").unwrap_or_else(|| panic!("no ssim output:\n{e}"));
    e[i + 4..].split_whitespace().next().unwrap().parse().unwrap()
}

/// RGB of one pixel of the frame at time `t`.
pub fn pixel(p: &Path, t: f64, x: u32, y: u32) -> [u8; 3] {
    let o = Command::new(&engine().ffmpeg)
        .args(["-v", "error", "-ss", &format!("{t}"), "-i"])
        .arg(p)
        .args(["-frames:v", "1", "-vf", &format!("format=rgb24,crop=1:1:{x}:{y}"), "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert_eq!(o.stdout.len(), 3, "pixel read failed: {}", String::from_utf8_lossy(&o.stderr));
    [o.stdout[0], o.stdout[1], o.stdout[2]]
}

pub fn close(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tol)
}

pub struct Fixtures {
    pub dir: tempfile::TempDir,
}

impl Fixtures {
    pub fn new() -> Self {
        Fixtures { dir: tempfile::tempdir().unwrap() }
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    /// 320x240 30 fps H.264 + AAC, keyframe every second.
    pub fn basic(&self, name: &str, secs: f64) -> PathBuf {
        let p = self.path(name);
        let d = format!("{secs}");
        ffmpeg(&[
            "-f", "lavfi", "-i", &format!("testsrc2=s=320x240:r=30:d={d}"),
            "-f", "lavfi", "-i", &format!("sine=f=440:sample_rate=48000:d={d}"),
            "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k", "-shortest",
            p.to_str().unwrap(),
        ]);
        p
    }
    pub fn custom(&self, name: &str, vsrc: &str, audio: bool, extra: &[&str]) -> PathBuf {
        let p = self.path(name);
        let mut a: Vec<String> = vec!["-f".into(), "lavfi".into(), "-i".into(), vsrc.into()];
        if audio {
            a.extend(["-f", "lavfi", "-i", "sine=f=330:sample_rate=44100:d=900"].map(String::from));
        }
        a.extend(extra.iter().map(|s| s.to_string()));
        if audio {
            a.push("-shortest".into());
        }
        a.push(p.to_str().unwrap().into());
        let refs: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
        ffmpeg(&refs);
        p
    }
    pub fn solid_png(&self, name: &str, color: &str, w: u32, h: u32) -> PathBuf {
        let p = self.path(name);
        ffmpeg(&["-f", "lavfi", "-i", &format!("color=c={color}:s={w}x{h}:d=1"), "-frames:v", "1", "-update", "1", p.to_str().unwrap()]);
        p
    }
}

pub fn ctx(fx: &Fixtures) -> JobContext {
    let id = uuid::Uuid::new_v4().simple().to_string();
    JobContext { job_id: id.clone(), temp_dir: fx.dir.path().join(format!("tmp-{id}")), allowed_output_folder: None, force_software: false }
}

pub fn run_job(fx: &Fixtures, req: JobRequest) -> Result<JobResult> {
    let c = ctx(fx);
    let cancel = CancelToken::new();
    let cb = |_p: Progress| {};
    execute(engine(), &req, &c, &cancel, &cb, None)
}

pub fn out(fx: &Fixtures, name: &str, format: Format, quality: Quality) -> OutputSettings {
    OutputSettings {
        path: fx.path(name),
        format,
        quality,
        max_short_side: None,
        strip_metadata: true,
        overwrite_confirmed: false,
        encoder: None,
        video_kbps: None,
    }
}

pub fn export(source: &Path, output: OutputSettings) -> ExportJob {
    ExportJob { source: source.to_path_buf(), trim: None, speed: None, overlays: vec![], fast_cut: false, output }
}

/// No leftover partial files in a folder.
pub fn no_partials(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part"))
}

/// True when two paths name the same file (Windows may give \\?\ or 8.3
/// short forms of the same path).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let s = c.to_string_lossy().to_string();
        s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s).to_lowercase()
    };
    norm(a) == norm(b)
}
