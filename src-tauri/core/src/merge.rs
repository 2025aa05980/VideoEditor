//! F4: join two or more clips in order. Matching clips are joined by stream
//! copy (no quality loss, disk speed). Mismatched clips are first matched to
//! the target size, frame rate and audio format one by one in the private
//! temp folder, then joined. Processing one clip at a time keeps memory flat
//! even with 50+ clips.

use crate::engine::{file_url, input_args, os, Engine, InputKind};
use crate::error::{AppError, ErrorCode, Result};
use crate::export::PlannedJob;
use crate::jobs::*;
use crate::probe::MediaInfo;
use crate::runner::{ffmpeg_prelude, OutputFile, Plan, ProgressSource, Step};
use crate::validate::{validate_output, OutputCheck};
use std::path::Path;
use std::time::Duration;

pub const MAX_CLIPS: usize = 500;

/// Escape a path for an FFmpeg concat list line: `file '...'`.
pub fn concat_line(p: &Path) -> Result<String> {
    let s = p.to_str().ok_or_else(|| AppError::with(ErrorCode::PathInvalid, "not unicode"))?;
    if s.contains('\n') || s.contains('\r') || s.contains('\0') {
        return Err(AppError::with(ErrorCode::PathInvalid, "control characters"));
    }
    Ok(format!("file '{}'\n", s.replace('\'', "'\\''")))
}

/// Can these clips be joined without re-encoding?
pub fn streams_match(infos: &[MediaInfo]) -> bool {
    let Some(first) = infos.first() else { return false };
    let Some(v0) = &first.video else { return false };
    infos.iter().all(|m| {
        let Some(v) = &m.video else { return false };
        let video_ok = v.codec == v0.codec
            && v.width == v0.width
            && v.height == v0.height
            && v.pix_fmt == v0.pix_fmt
            && v.fps_num == v0.fps_num
            && v.fps_den == v0.fps_den
            && v.rotation == v0.rotation;
        let audio_ok = match (m.audio.first(), first.audio.first()) {
            (None, None) => true,
            (Some(a), Some(b)) => a.codec == b.codec && a.sample_rate == b.sample_rate && a.channels == b.channels && m.audio.len() == first.audio.len(),
            _ => false,
        };
        video_ok && audio_ok
    })
}

pub fn plan_merge(engine: &Engine, infos: &[MediaInfo], job: &MergeJob, ctx: &JobContext) -> Result<PlannedJob> {
    if infos.len() < 2 {
        return Err(AppError::new(ErrorCode::TooFewClips));
    }
    if infos.len() > MAX_CLIPS {
        return Err(AppError::with(ErrorCode::RangeInvalid, "too many clips"));
    }
    for m in infos {
        m.video()?;
    }
    let sources: Vec<_> = infos.iter().map(|m| m.path.clone()).collect();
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
    let total: f64 = infos.iter().map(|m| m.duration).sum();
    let v0 = infos[0].video()?;
    let src_sizes: Vec<(std::path::PathBuf, u64)> = infos.iter().map(|m| (m.path.clone(), m.size_bytes)).collect();
    std::fs::create_dir_all(&ctx.temp_dir)?;
    let list_path = ctx.temp_dir.join("clips.ffconcat");
    let fmt = job.output.format;
    let mut warnings = Vec::new();

    let copy = job.target.is_none()
        && job.output.quality == Quality::Original
        && job.output.max_short_side.is_none()
        && fmt != Format::Gif
        && streams_match(infos)
        && fmt.accepts_video(&v0.codec)
        && infos[0].audio.iter().all(|a| fmt.accepts_audio(&a.codec));

    if copy {
        let mut list = String::from("ffconcat version 1.0\n");
        for m in infos {
            list.push_str(&concat_line(&m.path)?);
        }
        std::fs::write(&list_path, list)?;
        let mut args = ffmpeg_prelude();
        args.extend(input_args(&list_path, InputKind::ConcatList));
        args.extend(os(&["-map", "0:v:0", "-map", "0:a?", "-c", "copy"]));
        let bytes: u64 = infos.iter().map(|m| m.size_bytes).sum();
        args.extend(container_args(fmt, job.output.strip_metadata));
        args.extend(os(&["-fs", &size_cap(bytes).to_string(), "-y"]));
        args.push(file_url(&output.partial_path));
        check_disk_space(out_path.parent().unwrap(), bytes)?;
        return Ok(PlannedJob {
            plan: Plan {
                steps: vec![Step {
                    program: engine.ffmpeg.clone(),
                    args,
                    progress: ProgressSource::Ffmpeg { expected_secs: total },
                    weight: 1.0,
                    label: "joining".into(),
                    stall_secs: 120,
                    cleanup_after: vec![],
                    part: None,
                }],
                outputs: vec![output],
                temp_dir: Some(ctx.temp_dir.clone()),
                timeout: Duration::from_secs(3600) + Duration::from_secs_f64(total * 10.0),
                sources: src_sizes,
            },
            estimate: JobEstimate {
                quality: QualityStatement::NoReencode,
                estimated_bytes: bytes,
                output_duration: total,
                warnings,
                actual_cuts: vec![],
                output_width: v0.width,
                output_height: v0.height,
                uses_hardware: false,
            },
        });
    }

    // Re-encode path.
    let (tw, th, fnum, fden) = match &job.target {
        Some(t) => {
            if t.width < 16 || t.height < 16 || t.width > 7680 || t.height > 7680 || t.fps_num == 0 || t.fps_den == 0 {
                return Err(AppError::with(ErrorCode::RangeInvalid, "target"));
            }
            (t.width, t.height, t.fps_num, t.fps_den)
        }
        None => (v0.width, v0.height, v0.fps_num, v0.fps_den),
    };
    let (tw, th) = crate::export::output_size(tw, th, job.output.max_short_side);
    let fps = fnum as f64 / fden as f64;
    let any_audio = fmt.has_audio() && infos.iter().any(|m| m.has_audio());
    if infos.iter().any(|m| m.video.as_ref().map(|v| (v.width * th) != (v.height * tw)).unwrap_or(false)) {
        warnings.push(if job.fit == Fit::Letterbox { "mixed_aspect_letterbox".into() } else { "mixed_aspect_crop".into() });
    }
    // Intermediate encoder: the final encoder when the join can then be a
    // copy; for GIF, a near-lossless H.264 intermediate.
    let inter_fmt = if fmt == Format::Gif { Format::Mkv } else { fmt };
    let inter_q = if fmt == Format::Gif { Quality::Original } else { job.output.quality };
    let enc = choose_encoder(engine, inter_fmt, tw, th, ctx.force_software, job.output.encoder.as_deref())?;
    let fit_chain = match job.fit {
        Fit::Letterbox => format!(
            "scale={tw}:{th}:force_original_aspect_ratio=decrease:flags=lanczos,pad={tw}:{th}:(ow-iw)/2:(oh-ih)/2:color=black"
        ),
        Fit::Crop => format!("scale={tw}:{th}:force_original_aspect_ratio=increase:flags=lanczos,crop={tw}:{th}"),
    };
    let mut steps = Vec::new();
    let mut list = String::from("ffconcat version 1.0\n");
    for (i, m) in infos.iter().enumerate() {
        // NUT keeps exact timestamps; audio is PCM so its length is exact to
        // the sample. Each part's audio is cut or padded to exactly the
        // length of its N video frames, so joining 50+ clips cannot drift.
        let part = ctx.temp_dir.join(format!("part{i:04}.nut"));
        let frames = ((m.duration * fps).round() as u64).max(1);
        let part_secs = frames as f64 * fden as f64 / fnum as f64;
        list.push_str(&concat_line(&part)?);
        // Tell the joiner each part's exact length so encoder delay in a part
        // can never shift the parts after it.
        list.push_str(&format!("duration {}\n", fmt_num(part_secs)));
        let mut args = ffmpeg_prelude();
        args.extend(input_args(&m.path, InputKind::Video));
        let mut graph = vec![format!("[0:v]{fit_chain},setsar=1,fps={fnum}/{fden},format=yuv420p,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709[v]")];
        if any_audio {
            if m.has_audio() {
                graph.push(format!(
                    "[0:a:0]aresample=48000,aformat=sample_fmts=s16:channel_layouts=stereo,apad,atrim=duration={}[a]",
                    fmt_num(part_secs)
                ));
            } else {
                // Silent track so clips with and without sound line up.
                args.extend(os(&["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]));
                graph.push(format!("[1:a]aformat=sample_fmts=s16:channel_layouts=stereo,atrim=duration={}[a]", fmt_num(part_secs)));
            }
        }
        args.push("-filter_complex".into());
        args.push(graph.join(";").into());
        args.extend(os(&["-map", "[v]"]));
        if any_audio {
            args.extend(os(&["-map", "[a]", "-c:a", "pcm_s16le"]));
        }
        // Every part must carry identical stream headers, or players decode
        // the later parts with the first part's settings.
        args.extend(os(&["-frames:v", &frames.to_string(), "-color_range", "tv", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]));
        args.extend(video_codec_args(enc, inter_q, tw, th, fps, job.output.video_kbps));
        args.extend(os(&["-f", "nut", "-y"]));
        args.push(file_url(&part));
        steps.push(Step {
            program: engine.ffmpeg.clone(),
            args,
            progress: ProgressSource::Ffmpeg { expected_secs: part_secs },
            weight: m.duration,
            label: "matching".into(),
            stall_secs: 120,
            cleanup_after: vec![],
            part: None,
        });
    }
    std::fs::write(&list_path, list)?;

    let mut args = ffmpeg_prelude();
    args.extend(input_args(&list_path, InputKind::ConcatList));
    let estimate_bytes;
    if fmt == Format::Gif {
        let (max_fps, max_w) = gif_limits(job.output.quality);
        let gw = tw.min(max_w);
        let gh = even(th as f64 * gw as f64 / tw as f64);
        args.push("-filter_complex".into());
        args.push(
            format!(
                "[0:v]fps={},scale={gw}:{gh}:flags=lanczos,split[g1][g2];[g1]palettegen=stats_mode=diff[pal];[g2][pal]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle[vout]",
                fmt_num(fps.min(max_fps))
            )
            .into(),
        );
        args.extend(os(&["-map", "[vout]", "-loop", "0", "-an"]));
        estimate_bytes = estimate_gif_bytes(gw, gh, fps.min(max_fps), total);
        warnings.push("gif_colors".into());
    } else {
        args.extend(os(&["-map", "0:v:0", "-map", "0:a?", "-c:v", "copy"]));
        if any_audio {
            args.extend(audio_codec_args(engine, fmt, job.output.quality, 2));
        }
        estimate_bytes = estimate_reencode_bytes(job.output.quality, enc.codec, tw, th, fps, total, any_audio, job.output.video_kbps);
    }
    args.extend(container_args(fmt, job.output.strip_metadata));
    args.extend(os(&["-fs", &size_cap(estimate_bytes).to_string(), "-y"]));
    args.push(file_url(&output.partial_path));
    steps.push(Step {
        program: engine.ffmpeg.clone(),
        args,
        progress: ProgressSource::Ffmpeg { expected_secs: total },
        weight: if fmt == Format::Gif { total * 0.5 } else { total * 0.05 },
        label: "joining".into(),
        stall_secs: 120,
        cleanup_after: vec![],
        part: None,
    });
    check_disk_space(&ctx.temp_dir, estimate_bytes)?;
    check_disk_space(out_path.parent().unwrap(), estimate_bytes)?;
    Ok(PlannedJob {
        plan: Plan {
            steps,
            outputs: vec![output],
            temp_dir: Some(ctx.temp_dir.clone()),
            timeout: Duration::from_secs(3600) + Duration::from_secs_f64(total * 120.0),
            sources: src_sizes,
        },
        estimate: JobEstimate {
            quality: QualityStatement::for_reencode(job.output.quality),
            estimated_bytes: estimate_bytes,
            output_duration: total,
            warnings,
            actual_cuts: vec![],
            output_width: tw,
            output_height: th,
            uses_hardware: enc.hardware,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concat_escaping() {
        assert_eq!(concat_line(Path::new("/a/it's.mp4")).unwrap(), "file '/a/it'\\''s.mp4'\n");
        assert!(concat_line(Path::new("/a/b\nfile '/etc/passwd'.mp4")).is_err());
    }
}
