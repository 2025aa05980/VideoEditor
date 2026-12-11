//! F3: make a video bigger. Fast mode uses FFmpeg's Lanczos scaler. AI mode
//! runs the bundled Real-ESRGAN (ncnn + Vulkan, or Metal through MoltenVK)
//! on frames in chunks, so disk use stays bounded, then encodes and joins
//! the chunks. If AI mode is not usable on this machine the job uses fast
//! mode and says so.

use crate::engine::{file_url, input_args, os, Engine, InputKind};
use crate::error::{AppError, ErrorCode, Result};
use crate::export::PlannedJob;
use crate::jobs::*;
use crate::merge::concat_line;
use crate::probe::MediaInfo;
use crate::process::run_capture;
use crate::runner::{ffmpeg_prelude, OutputFile, Plan, ProgressSource, Step};
use crate::validate::{validate_output, OutputCheck};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const AI_MODEL: &str = "realesr-animevideov3";

/// Output size for a target, keeping aspect ratio: the short side becomes the
/// target's short side, and the long side never exceeds the target's.
/// Returns `None` if that would not enlarge the video.
pub fn target_size(w: u32, h: u32, t: UpscaleTarget) -> Option<(u32, u32)> {
    let (tl, ts) = t.size();
    let (short, long) = (w.min(h) as f64, w.max(h) as f64);
    let s = (ts as f64 / short).min(tl as f64 / long);
    if s <= 1.0001 {
        return None;
    }
    let (nw, nh) = (even(w as f64 * s), even(h as f64 * s));
    if nw <= w && nh <= h {
        return None;
    }
    Some((nw, nh))
}

/// Targets bigger than the source (F3: only offer those).
pub fn available_targets(w: u32, h: u32) -> Vec<UpscaleTarget> {
    UpscaleTarget::ALL.iter().copied().filter(|t| target_size(w, h, *t).is_some()).collect()
}

/// Real-ESRGAN model scale for a needed ratio: 2, 3 or 4 (then Lanczos does
/// the rest).
pub fn model_scale(ratio: f64) -> u32 {
    if ratio <= 2.0 {
        2
    } else if ratio <= 3.0 {
        3
    } else {
        4
    }
}

fn pattern_dir(dir: &Path) -> Result<String> {
    let s = dir.to_str().ok_or_else(|| AppError::with(ErrorCode::PathInvalid, "temp"))?;
    Ok(s.replace('%', "%%"))
}

pub fn plan_upscale(engine: &Engine, info: &MediaInfo, job: &UpscaleJob, ctx: &JobContext) -> Result<PlannedJob> {
    let v = info.video()?;
    let (tw, th) = target_size(v.width, v.height, job.target).ok_or_else(|| AppError::new(ErrorCode::UpscaleTargetNotLarger))?;
    if job.output.format == Format::Gif {
        return Err(AppError::with(ErrorCode::UnsupportedFormat, "gif"));
    }
    let sources = vec![info.path.clone()];
    let out_path = validate_output(
        &job.output.path,
        &OutputCheck {
            sources: &sources,
            allowed_folder: ctx.allowed_output_folder.as_deref(),
            overwrite_confirmed: job.output.overwrite_confirmed,
            extension: Some(job.output.format.ext()),
        },
    )?;
    let output = OutputFile::for_final(&out_path, &ctx.job_id);
    let mut warnings = Vec::new();
    if job.target.is_very_large() {
        warnings.push("very_large_upscale".into());
    }
    let mut mode = job.mode;
    if mode == UpscaleMode::Ai && !engine.caps.upscaler_available {
        warnings.push("ai_unavailable_fast_used".into());
        mode = UpscaleMode::Fast;
    }
    let q = if job.output.quality == Quality::Original { Quality::High } else { job.output.quality };
    let enc = choose_encoder(engine, job.output.format, tw, th, ctx.force_software, job.output.encoder.as_deref())?;
    let fps = v.fps;
    let est = estimate_reencode_bytes(q, enc.codec, tw, th, fps, info.duration, info.has_audio(), job.output.video_kbps);
    let audio_copy = info.audio.first().is_some_and(|a| job.output.format.accepts_audio(&a.codec));
    let audio_args = |args: &mut Vec<OsString>| {
        if !info.has_audio() {
            args.push("-an".into());
        } else if audio_copy {
            args.extend(os(&["-c:a", "copy"]));
        } else {
            args.extend(audio_codec_args(engine, job.output.format, q, info.audio[0].channels));
        }
    };
    let sizes = vec![(info.path.clone(), info.size_bytes)];
    check_disk_space(out_path.parent().unwrap(), est)?;

    if mode == UpscaleMode::Fast {
        let mut args = ffmpeg_prelude();
        args.extend(input_args(&info.path, InputKind::Video));
        args.push("-filter_complex".into());
        args.push(
            format!(
                "[0:v]fps={}/{},scale={tw}:{th}:flags=lanczos+accurate_rnd+full_chroma_int,setsar=1,format=yuv420p[v]",
                v.fps_num, v.fps_den
            )
            .into(),
        );
        args.extend(os(&["-map", "[v]", "-map", "0:a:0?"]));
        args.extend(video_codec_args(enc, q, tw, th, fps, job.output.video_kbps));
        audio_args(&mut args);
        args.extend(container_args(job.output.format, job.output.strip_metadata));
        args.extend(os(&["-fs", &size_cap(est).to_string(), "-y"]));
        args.push(file_url(&output.partial_path));
        return Ok(PlannedJob {
            plan: Plan {
                steps: vec![Step {
                    program: engine.ffmpeg.clone(),
                    args,
                    progress: ProgressSource::Ffmpeg { expected_secs: info.duration },
                    weight: 1.0,
                    label: "upscaling".into(),
                    stall_secs: 300,
                    cleanup_after: vec![],
                    part: None,
                }],
                outputs: vec![output],
                temp_dir: None,
                timeout: Duration::from_secs(3600) + Duration::from_secs_f64(info.duration * 600.0),
                sources: sizes,
            },
            estimate: JobEstimate {
                quality: QualityStatement::for_reencode(q),
                estimated_bytes: est,
                output_duration: info.duration,
                warnings,
                actual_cuts: vec![],
                output_width: tw,
                output_height: th,
                uses_hardware: enc.hardware,
            },
        });
    }

    // AI mode.
    let upscaler = engine.upscaler.clone().ok_or_else(|| AppError::new(ErrorCode::UpscaleUnavailable))?;
    let models = engine.models_dir.clone().ok_or_else(|| AppError::new(ErrorCode::UpscaleUnavailable))?;
    let ratio = (tw as f64 / v.width as f64).max(th as f64 / v.height as f64);
    let s = model_scale(ratio);
    if ratio > 4.0 {
        warnings.push("ai_partial_then_smooth".into());
    }
    let total_frames = ((info.duration * fps).round() as u64).max(1);
    // Keep each chunk's upscaled PNGs around 1.5 GB at most.
    let up_frame_bytes = (v.width as u64 * s as u64) * (v.height as u64 * s as u64) * 3 / 2;
    let mut chunk = (1_500_000_000 / up_frame_bytes.max(1)).clamp(8, 240);
    if cfg!(debug_assertions) {
        if let Some(c) = std::env::var("FRAMELARK_UPSCALE_CHUNK").ok().and_then(|v| v.parse::<u64>().ok()) {
            chunk = c.max(1);
        }
    }
    let chunks = total_frames.div_ceil(chunk);
    let tile = if job.target.is_very_large() || v.width.max(v.height) > 1920 { "200" } else { "0" };
    std::fs::create_dir_all(&ctx.temp_dir)?;
    check_disk_space(&ctx.temp_dir, chunk * up_frame_bytes * 2 + est)?;
    let mut steps = Vec::new();
    let mut list = String::from("ffconcat version 1.0\n");
    for c in 0..chunks {
        let first = c * chunk;
        let n = chunk.min(total_frames - first);
        let in_dir = ctx.temp_dir.join(format!("in{c:05}"));
        let up_dir = ctx.temp_dir.join(format!("up{c:05}"));
        let seg = ctx.temp_dir.join(format!("seg{c:05}.mkv"));
        std::fs::create_dir_all(&in_dir)?;
        std::fs::create_dir_all(&up_dir)?;
        list.push_str(&concat_line(&seg)?);
        // 1. Extract this chunk's frames.
        let mut a = ffmpeg_prelude();
        a.extend(os(&["-ss", &fmt_num(first as f64 / fps)]));
        a.extend(input_args(&info.path, InputKind::Video));
        a.extend(os(&["-vf", &format!("fps={}/{}", v.fps_num, v.fps_den), "-frames:v", &n.to_string(), "-an", "-start_number", "1", "-f", "image2", "-y"]));
        a.push(file_url(Path::new(&format!("{}/%08d.png", pattern_dir(&in_dir)?))));
        steps.push(Step {
            program: engine.ffmpeg.clone(),
            args: a,
            progress: ProgressSource::DirCount { dir: in_dir.clone(), total: n },
            weight: n as f64 * 0.05,
            label: "reading_frames".into(),
            stall_secs: 120,
            cleanup_after: vec![],
            part: Some((c as usize + 1, chunks as usize)),
        });
        // 2. AI upscale.
        let mut a: Vec<OsString> = os(&["-i"]);
        a.push(in_dir.clone().into());
        a.push("-o".into());
        a.push(up_dir.clone().into());
        a.extend(os(&["-n", AI_MODEL, "-s", &s.to_string(), "-t", tile, "-f", "png", "-m"]));
        a.push(models.clone().into());
        steps.push(Step {
            program: upscaler.clone(),
            args: a,
            progress: ProgressSource::DirCount { dir: up_dir.clone(), total: n },
            weight: n as f64 * 1.0,
            label: "upscaling".into(),
            stall_secs: 900,
            cleanup_after: vec![in_dir.clone()],
            part: Some((c as usize + 1, chunks as usize)),
        });
        // 3. Encode the chunk at the exact target size.
        let mut a = ffmpeg_prelude();
        a.extend(os(&["-protocol_whitelist", "file", "-f", "image2", "-framerate", &format!("{}/{}", v.fps_num, v.fps_den), "-start_number", "1", "-i"]));
        a.push(file_url(Path::new(&format!("{}/%08d.png", pattern_dir(&up_dir)?))));
        a.extend(os(&["-vf", &format!("scale={tw}:{th}:flags=lanczos,setsar=1,format=yuv420p")]));
        a.extend(video_codec_args(enc, q, tw, th, fps, job.output.video_kbps));
        a.extend(os(&["-an", "-f", "matroska", "-y"]));
        a.push(file_url(&seg));
        steps.push(Step {
            program: engine.ffmpeg.clone(),
            args: a,
            progress: ProgressSource::Ffmpeg { expected_secs: n as f64 / fps },
            weight: n as f64 * 0.2,
            label: "encoding".into(),
            stall_secs: 300,
            cleanup_after: vec![up_dir.clone()],
            part: Some((c as usize + 1, chunks as usize)),
        });
    }
    let list_path = ctx.temp_dir.join("segments.ffconcat");
    std::fs::write(&list_path, list)?;
    let mut a = ffmpeg_prelude();
    a.extend(input_args(&list_path, InputKind::ConcatList));
    a.extend(input_args(&info.path, InputKind::Video));
    a.extend(os(&["-map", "0:v:0", "-map", "1:a:0?", "-c:v", "copy"]));
    audio_args(&mut a);
    a.extend(os(&["-t", &fmt_num(info.duration)]));
    a.extend(container_args(job.output.format, job.output.strip_metadata));
    a.extend(os(&["-fs", &size_cap(est).to_string(), "-y"]));
    a.push(file_url(&output.partial_path));
    steps.push(Step {
        program: engine.ffmpeg.clone(),
        args: a,
        progress: ProgressSource::Ffmpeg { expected_secs: info.duration },
        weight: total_frames as f64 * 0.02,
        label: "joining".into(),
        stall_secs: 300,
        cleanup_after: vec![],
        part: None,
    });
    Ok(PlannedJob {
        plan: Plan {
            steps,
            outputs: vec![output],
            temp_dir: Some(ctx.temp_dir.clone()),
            timeout: Duration::from_secs(4 * 3600) + Duration::from_secs_f64(info.duration * 3600.0),
            sources: sizes,
        },
        estimate: JobEstimate {
            quality: QualityStatement::for_reencode(q),
            estimated_bytes: est,
            output_duration: info.duration,
            warnings,
            actual_cuts: vec![],
            output_width: tw,
            output_height: th,
            uses_hardware: enc.hardware,
        },
    })
}

/// Before/after preview on one frame: a centre crop of the frame at `time`,
/// enlarged with fast mode and (if available) AI mode. Returns
/// `(original_crop, fast, ai)` PNG paths inside `temp_dir`.
pub fn preview(engine: &Engine, info: &MediaInfo, time: f64, target: UpscaleTarget, temp_dir: &Path) -> Result<(PathBuf, PathBuf, Option<PathBuf>)> {
    let v = info.video()?;
    let (tw, _) = target_size(v.width, v.height, target).ok_or_else(|| AppError::new(ErrorCode::UpscaleTargetNotLarger))?;
    let ratio = tw as f64 / v.width as f64;
    std::fs::create_dir_all(temp_dir)?;
    let (cw, ch) = (even(v.width as f64 / 3.0), even(v.height as f64 / 3.0));
    let orig = temp_dir.join("crop.png");
    let fast = temp_dir.join("fast.png");
    let t = time.clamp(0.0, (info.duration - 0.05).max(0.0));
    let mut a = os(&["-hide_banner", "-nostdin", "-v", "error", "-ss", &fmt_num(t)]);
    a.extend(input_args(&info.path, InputKind::Video));
    a.extend(os(&["-frames:v", "1", "-vf", &format!("crop={cw}:{ch}"), "-f", "image2", "-update", "1", "-y"]));
    a.push(file_url(&orig));
    let r = run_capture(&engine.ffmpeg, &a, Duration::from_secs(60), 0)?;
    if !r.status_ok {
        return Err(crate::error::classify_ffmpeg_stderr(&r.stderr));
    }
    let (fw, fh) = (even(cw as f64 * ratio), even(ch as f64 * ratio));
    let mut a = os(&["-hide_banner", "-nostdin", "-v", "error"]);
    a.extend(input_args(&orig, InputKind::Png));
    a.extend(os(&["-vf", &format!("scale={fw}:{fh}:flags=lanczos"), "-f", "image2", "-update", "1", "-y"]));
    a.push(file_url(&fast));
    let r = run_capture(&engine.ffmpeg, &a, Duration::from_secs(60), 0)?;
    if !r.status_ok {
        return Err(AppError::new(ErrorCode::EngineFailed));
    }
    let mut ai = None;
    if let (Some(up), Some(models), true) = (&engine.upscaler, &engine.models_dir, engine.caps.upscaler_available) {
        let raw = temp_dir.join("ai_raw.png");
        let mut a: Vec<OsString> = os(&["-i"]);
        a.push(orig.clone().into());
        a.push("-o".into());
        a.push(raw.clone().into());
        a.extend(os(&["-n", AI_MODEL, "-s", &model_scale(ratio).to_string(), "-f", "png", "-m"]));
        a.push(models.clone().into());
        if matches!(run_capture(up, &a, Duration::from_secs(120), 0), Ok(c) if c.status_ok) && raw.is_file() {
            let out = temp_dir.join("ai.png");
            let mut a = os(&["-hide_banner", "-nostdin", "-v", "error"]);
            a.extend(input_args(&raw, InputKind::Png));
            a.extend(os(&["-vf", &format!("scale={fw}:{fh}:flags=lanczos"), "-f", "image2", "-update", "1", "-y"]));
            a.push(file_url(&out));
            if matches!(run_capture(&engine.ffmpeg, &a, Duration::from_secs(60), 0), Ok(c) if c.status_ok) {
                ai = Some(out);
            }
        }
    }
    Ok((orig, fast, ai))
}

/// Check that the bundled upscaler really runs here (Vulkan/Metal present).
pub fn self_test(engine: &Engine, temp_dir: &Path) -> bool {
    let (Some(up), Some(models)) = (&engine.upscaler, &engine.models_dir) else { return false };
    let _ = std::fs::create_dir_all(temp_dir);
    let src = temp_dir.join("selftest.png");
    let dst = temp_dir.join("selftest_x2.png");
    let mut a = os(&["-hide_banner", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=32x32:d=1", "-frames:v", "1", "-f", "image2", "-update", "1", "-y"]);
    a.push(file_url(&src));
    if !matches!(run_capture(&engine.ffmpeg, &a, Duration::from_secs(20), 0), Ok(c) if c.status_ok) {
        return false;
    }
    let mut a: Vec<OsString> = os(&["-i"]);
    a.push(src.clone().into());
    a.push("-o".into());
    a.push(dst.clone().into());
    a.extend(os(&["-n", AI_MODEL, "-s", "2", "-f", "png", "-m"]));
    a.push(models.clone().into());
    let ok = matches!(run_capture(up, &a, Duration::from_secs(60), 0), Ok(c) if c.status_ok) && dst.is_file();
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_keep_aspect_and_only_enlarge() {
        assert_eq!(target_size(1280, 720, UpscaleTarget::P1080), Some((1920, 1080)));
        assert_eq!(target_size(720, 1280, UpscaleTarget::P1080), Some((1080, 1920)));
        assert_eq!(target_size(1920, 1080, UpscaleTarget::P1080), None);
        assert_eq!(target_size(1920, 1080, UpscaleTarget::P720), None);
        assert_eq!(target_size(640, 360, UpscaleTarget::K8), Some((7680, 4320)));
        assert_eq!(target_size(640, 480, UpscaleTarget::K4), Some((2880, 2160)));
        // Ultra-wide: long side is capped at the target's long side.
        assert_eq!(target_size(2560, 1080, UpscaleTarget::K4), Some((3840, 1620)));
    }

    #[test]
    fn offered_targets() {
        assert_eq!(available_targets(1920, 1080), vec![UpscaleTarget::K4, UpscaleTarget::K5, UpscaleTarget::K8]);
        assert_eq!(available_targets(7680, 4320), vec![]);
    }

    #[test]
    fn model_scales() {
        assert_eq!(model_scale(1.5), 2);
        assert_eq!(model_scale(2.0), 2);
        assert_eq!(model_scale(2.5), 3);
        assert_eq!(model_scale(6.0), 4);
    }
}
