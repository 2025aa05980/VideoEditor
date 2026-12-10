//! F1: open and inspect a file with ffprobe.

use crate::engine::{file_url, os, Engine, VIDEO_DEMUXERS};
use crate::error::{classify_ffmpeg_stderr, AppError, ErrorCode, Result};
use crate::process::run_capture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const FOUR_GB: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoInfo {
    pub codec: String,
    /// Width and height as displayed (after rotation).
    pub width: u32,
    pub height: u32,
    pub rotation: i32,
    /// Average frame rate as a fraction.
    pub fps_num: u32,
    pub fps_den: u32,
    pub fps: f64,
    pub variable_frame_rate: bool,
    pub pix_fmt: String,
    pub bit_rate: Option<u64>,
    /// "SDR" or "HDR" guess from the colour transfer.
    pub hdr: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioInfo {
    pub index: u32,
    pub codec: String,
    pub channels: u32,
    pub sample_rate: u32,
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub container: String,
    pub duration: f64,
    pub video: Option<VideoInfo>,
    pub audio: Vec<AudioInfo>,
    /// Plain flags the UI explains: "variable_frame_rate", "rotated",
    /// "no_audio", "large_file", "hdr".
    pub notes: Vec<String>,
}

impl MediaInfo {
    pub fn has_audio(&self) -> bool {
        !self.audio.is_empty()
    }
    pub fn video(&self) -> Result<&VideoInfo> {
        self.video.as_ref().ok_or_else(|| AppError::new(ErrorCode::NoVideoStream))
    }
    /// Duration of one frame in seconds (1/30 if unknown).
    pub fn frame_duration(&self) -> f64 {
        match &self.video {
            Some(v) if v.fps > 0.0 => 1.0 / v.fps,
            _ => 1.0 / 30.0,
        }
    }
}

pub fn probe(engine: &Engine, path: &Path) -> Result<MediaInfo> {
    let path = crate::validate::validate_source(path)?;
    let size = std::fs::metadata(&path)?.len();
    let mut args = os(&[
        "-v", "error", "-hide_banner", "-protocol_whitelist", "file", "-format_whitelist", VIDEO_DEMUXERS,
        "-print_format", "json", "-show_format", "-show_streams",
    ]);
    args.push(file_url(&path));
    let out = run_capture(&engine.ffprobe, &args, PROBE_TIMEOUT, 8 << 20)?;
    if !out.status_ok {
        let e = classify_ffmpeg_stderr(&out.stderr);
        return Err(if e.code == ErrorCode::EngineFailed { AppError::new(ErrorCode::FileCorrupt) } else { e });
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| AppError::new(ErrorCode::FileCorrupt))?;
    parse_probe(&v, &path, size)
}

fn parse_ratio(s: Option<&str>) -> Option<(u32, u32)> {
    let s = s?;
    let (a, b) = s.split_once('/')?;
    let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
    if a == 0 || b == 0 {
        None
    } else {
        Some((a, b))
    }
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

fn rotation_of(stream: &Value) -> i32 {
    let mut r = 0.0;
    if let Some(list) = stream.get("side_data_list").and_then(|l| l.as_array()) {
        for sd in list {
            if let Some(x) = sd.get("rotation").and_then(num) {
                r = x;
            }
        }
    }
    if r == 0.0 {
        if let Some(x) = stream.pointer("/tags/rotate").and_then(num) {
            r = -x; // tag is clockwise, side data is counter-clockwise
        }
    }
    (r.round() as i32).rem_euclid(360)
}

pub fn parse_probe(v: &Value, path: &Path, size: u64) -> Result<MediaInfo> {
    let streams = v.get("streams").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let format = v.get("format").cloned().unwrap_or(Value::Null);
    let mut notes = Vec::new();

    let vstream = streams.iter().find(|s| {
        s.get("codec_type").and_then(|t| t.as_str()) == Some("video")
            && s.pointer("/disposition/attached_pic").and_then(|x| x.as_i64()) != Some(1)
    });
    let video = match vstream {
        Some(s) => {
            let codec = s.get("codec_name").and_then(|c| c.as_str()).unwrap_or("unknown").to_string();
            let cw = s.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let ch = s.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            if cw == 0 || ch == 0 {
                return Err(AppError::new(ErrorCode::UnsupportedCodec));
            }
            let rotation = rotation_of(s);
            let (width, height) = if rotation == 90 || rotation == 270 { (ch, cw) } else { (cw, ch) };
            let avg = parse_ratio(s.get("avg_frame_rate").and_then(|x| x.as_str()));
            let rfr = parse_ratio(s.get("r_frame_rate").and_then(|x| x.as_str()));
            let (fps_num, fps_den) = avg.or(rfr).unwrap_or((30, 1));
            let fps = fps_num as f64 / fps_den as f64;
            let vfr = match (avg, rfr) {
                (Some(a), Some(r)) => {
                    let (fa, fr) = (a.0 as f64 / a.1 as f64, r.0 as f64 / r.1 as f64);
                    (fa - fr).abs() / fr > 0.01 && codec != "gif"
                }
                _ => false,
            };
            let transfer = s.get("color_transfer").and_then(|x| x.as_str()).unwrap_or("");
            let hdr = matches!(transfer, "smpte2084" | "arib-std-b67");
            if rotation != 0 {
                notes.push("rotated".into());
            }
            if vfr {
                notes.push("variable_frame_rate".into());
            }
            if hdr {
                notes.push("hdr".into());
            }
            Some(VideoInfo {
                codec,
                width,
                height,
                rotation,
                fps_num,
                fps_den,
                fps,
                variable_frame_rate: vfr,
                pix_fmt: s.get("pix_fmt").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                bit_rate: s.get("bit_rate").and_then(num).map(|b| b as u64),
                hdr,
            })
        }
        None => None,
    };

    let audio: Vec<AudioInfo> = streams
        .iter()
        .filter(|s| s.get("codec_type").and_then(|t| t.as_str()) == Some("audio"))
        .map(|s| AudioInfo {
            index: s.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            codec: s.get("codec_name").and_then(|c| c.as_str()).unwrap_or("unknown").to_string(),
            channels: s.get("channels").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            sample_rate: s.get("sample_rate").and_then(num).unwrap_or(0.0) as u32,
            language: s.pointer("/tags/language").and_then(|x| x.as_str()).map(String::from),
        })
        .collect();

    if video.is_none() && audio.is_empty() {
        return Err(AppError::new(ErrorCode::NoVideoStream));
    }
    if audio.is_empty() {
        notes.push("no_audio".into());
    }
    if size > FOUR_GB {
        notes.push("large_file".into());
    }

    let mut duration = format.get("duration").and_then(num).unwrap_or(0.0);
    if duration <= 0.0 {
        duration = streams.iter().filter_map(|s| s.get("duration").and_then(num)).fold(0.0, f64::max);
    }
    // Written so that NaN is rejected too.
    if duration.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !duration.is_finite() {
        return Err(AppError::new(ErrorCode::FileCorrupt));
    }

    Ok(MediaInfo {
        path: path.to_path_buf(),
        file_name: path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string(),
        size_bytes: size,
        container: format.get("format_name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        duration,
        video,
        audio,
        notes,
    })
}

/// Times (seconds) of keyframes near the given points, used for fast
/// stream-copy cuts. Reads packet flags only, so it is quick even for big files.
pub fn keyframes(engine: &Engine, path: &Path) -> Result<Vec<f64>> {
    let mut args = os(&[
        "-v", "error", "-protocol_whitelist", "file", "-format_whitelist", VIDEO_DEMUXERS,
        "-select_streams", "v:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0",
    ]);
    args.push(file_url(path));
    let out = run_capture(&engine.ffprobe, &args, Duration::from_secs(120), 64 << 20)?;
    if !out.status_ok {
        return Err(classify_ffmpeg_stderr(&out.stderr));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut k: Vec<f64> = text
        .lines()
        .filter_map(|l| {
            let mut it = l.split(',');
            let t = it.next()?.trim().parse::<f64>().ok()?;
            let flags = it.next()?;
            flags.contains('K').then_some(t)
        })
        .collect();
    k.sort_by(|a, b| a.partial_cmp(b).unwrap());
    k.dedup();
    Ok(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rotated_phone_video() {
        let v = json!({
            "streams": [
                {"index":0,"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
                 "avg_frame_rate":"2850/100","r_frame_rate":"30/1","pix_fmt":"yuv420p",
                 "side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]},
                {"index":1,"codec_type":"audio","codec_name":"aac","channels":2,"sample_rate":"48000"}
            ],
            "format": {"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"12.5"}
        });
        let m = parse_probe(&v, Path::new("/x/a.mp4"), 10).unwrap();
        let vi = m.video.unwrap();
        assert_eq!((vi.width, vi.height, vi.rotation), (1080, 1920, 270));
        assert!(vi.variable_frame_rate);
        assert!(m.notes.contains(&"rotated".to_string()));
        assert_eq!(m.audio.len(), 1);
        assert_eq!(m.duration, 12.5);
    }

    #[test]
    fn no_audio_and_cover_art_ignored() {
        let v = json!({
            "streams": [
                {"index":0,"codec_type":"video","codec_name":"mjpeg","width":10,"height":10,"disposition":{"attached_pic":1}},
                {"index":1,"codec_type":"video","codec_name":"vp9","width":640,"height":360,"avg_frame_rate":"25/1","r_frame_rate":"25/1"}
            ],
            "format": {"format_name":"matroska,webm","duration":"3"}
        });
        let m = parse_probe(&v, Path::new("/x/a.webm"), 10).unwrap();
        assert_eq!(m.video.unwrap().codec, "vp9");
        assert!(m.notes.contains(&"no_audio".to_string()));
    }

    #[test]
    fn rejects_streamless_and_durationless() {
        let v = json!({"streams": [], "format": {"duration":"3"}});
        assert_eq!(parse_probe(&v, Path::new("/x/a.mp4"), 1).unwrap_err().code, ErrorCode::NoVideoStream);
        let v = json!({"streams": [{"codec_type":"video","codec_name":"h264","width":2,"height":2}], "format": {}});
        assert_eq!(parse_probe(&v, Path::new("/x/a.mp4"), 1).unwrap_err().code, ErrorCode::FileCorrupt);
    }
}
