//! F2 + F5 (trim) + F6 + F7 + F9: one clip in, one file out.

use crate::engine::{file_url, input_args, os, Engine, InputKind, VCodec};
use crate::error::{AppError, ErrorCode, Result};
use crate::jobs::*;
use crate::overlay;
use crate::probe::{self, MediaInfo};
use crate::runner::{ffmpeg_prelude, OutputFile, Plan, ProgressSource, Step};
use crate::validate::{validate_output, validate_range, validate_speed, OutputCheck};
use std::ffi::OsString;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct PlannedJob {
    pub plan: Plan,
    pub estimate: JobEstimate,
}

/// Output duration after trim and speed change.
pub fn output_duration(clip_len: f64, speed: Option<&SpeedEdit>, trim_start: f64) -> f64 {
    match speed {
        None => clip_len,
        Some(s) if (s.factor - 1.0).abs() < 1e-9 => clip_len,
        Some(s) => match s.range {
            None => clip_len / s.factor,
            Some(r) => {
                let a = (r.start - trim_start).clamp(0.0, clip_len);
                let b = (r.end - trim_start).clamp(0.0, clip_len);
                clip_len - (b - a) + (b - a) / s.factor
            }
        },
    }
}

fn speed_is_identity(s: Option<&SpeedEdit>) -> bool {
    s.map(|s| (s.factor - 1.0).abs() < 1e-9).unwrap_or(true)
}

/// Even output size after the optional short-side cap.
pub fn output_size(w: u32, h: u32, max_short: Option<u32>) -> (u32, u32) {
    let (cw, ch) = cap_short_side(w, h, max_short);
    (cw - cw % 2, ch - ch % 2)
}

pub fn can_stream_copy(info: &MediaInfo, job: &ExportJob) -> bool {
    let out = &job.output;
    if out.quality != Quality::Original || !job.overlays.is_empty() || !speed_is_identity(job.speed.as_ref()) {
        return false;
    }
    if out.video_kbps.is_some() || (job.trim.is_some() && !job.fast_cut) {
        return false;
    }
    if let Some(v) = &info.video {
        if !out.format.accepts_video(&v.codec) {
            return false;
        }
        if cap_short_side(v.width, v.height, out.max_short_side) != (v.width, v.height) {
            return false;
        }
    } else if out.format == Format::Gif {
        return false;
    }
    if out.format.has_audio() && !info.audio.iter().all(|a| out.format.accepts_audio(&a.codec)) {
        return false;
    }
    true
}

/// Plan an export. `keyframes` is only needed for fast cuts and is fetched
/// lazily.
pub fn plan_export(engine: &Engine, info: &MediaInfo, job: &ExportJob, ctx: &JobContext) -> Result<PlannedJob> {
    if let Some(s) = &job.speed {
        validate_speed(s.factor)?;
        if let Some(r) = s.range {
            validate_range(r.start, r.end, info.duration)?;
        }
    }
    if let Some(t) = job.trim {
        validate_range(t.start, t.end, info.duration)?;
        if t.len() < info.frame_duration() * 0.999 {
            return Err(AppError::new(ErrorCode::ZeroLengthPart));
        }
    }
    overlay::validate_all(&job.overlays)?;
    if (job.speed.is_some() && !speed_is_identity(job.speed.as_ref()) || !job.overlays.is_empty() || job.output.format == Format::Gif) && info.video.is_none() {
        return Err(AppError::new(ErrorCode::NoVideoStream));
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

    let copy = can_stream_copy(info, job);
    let mut warnings = Vec::new();
    let mut actual_cuts = Vec::new();

    // Trim window.
    let (mut t_start, mut t_len) = match job.trim {
        Some(t) => (t.start, t.len()),
        None => (0.0, info.duration),
    };
    if copy && job.trim.is_some() && info.video.is_some() {
        // Stream copy can only start on a keyframe: snap back to the one at
        // or before the requested start and tell the user.
        let kf = probe::keyframes(engine, &info.path)?;
        let snapped = kf.iter().copied().filter(|k| *k <= t_start + 1e-3).fold(0.0, f64::max);
        t_len += t_start - snapped;
        t_start = snapped;
        actual_cuts.push(snapped);
        actual_cuts.push(t_start + t_len);
        warnings.push("fast_cut_keyframe".into());
    }
    let out_dur = output_duration(t_len, job.speed.as_ref(), t_start);

    let (src_w, src_h, fps) = info.video.as_ref().map(|v| (v.width, v.height, v.fps)).unwrap_or((0, 0, 30.0));
    let (mut out_w, mut out_h) = if info.video.is_some() { output_size(src_w, src_h, job.output.max_short_side) } else { (0, 0) };
    if job.output.format == Format::Gif {
        let (_, max_w) = gif_limits(job.output.quality);
        if out_w > max_w {
            out_h = even(out_h as f64 * max_w as f64 / out_w as f64);
            out_w = max_w;
        }
    }
    let audio_out = info.has_audio() && job.output.format.has_audio();
    if info.video.as_ref().is_some_and(|v| v.variable_frame_rate) && !copy {
        warnings.push("vfr_made_constant".into());
    }
    if info.video.as_ref().is_some_and(|v| v.hdr) && !copy {
        warnings.push("hdr_to_sdr".into());
    }

    let mut args: Vec<OsString> = ffmpeg_prelude();
    if job.trim.is_some() || t_start > 0.0 {
        args.extend(os(&["-ss", &fmt_num(t_start), "-t", &fmt_num(t_len)]));
    }
    args.extend(input_args(&info.path, InputKind::Video));

    let (estimate_bytes, quality, uses_hw);
    if copy {
        args.extend(os(&["-map", "0:v:0?", "-map", "0:a?", "-c", "copy", "-avoid_negative_ts", "make_zero"]));
        quality = QualityStatement::NoReencode;
        uses_hw = false;
        estimate_bytes = (info.size_bytes as f64 * (t_len / info.duration).min(1.0)) as u64;
        out_w = src_w;
        out_h = src_h;
    } else {
        // Overlay inputs come after the source.
        let mut ov_list = job.overlays.clone();
        ov_list.sort_by_key(|o| o.z);
        let (ov_parts, ov_out, used) = overlay::build_filter(&ov_list, "0:v", 1, src_w, src_h, t_start, t_len);
        for o in &used {
            args.extend(input_args(&o.image, o.input_kind()));
        }
        let mut graph: Vec<String> = Vec::new();
        let mut vlabel = String::new();
        let mut alabel = String::new();
        if info.video.is_some() {
            graph.extend(ov_parts);
            vlabel = ov_out;
        }
        if audio_out {
            alabel = "0:a:0".into();
        }
        let sr = info.audio.first().map(|a| a.sample_rate).filter(|r| *r > 0).unwrap_or(48000);
        if let Some(s) = job.speed.as_ref().filter(|s| (s.factor - 1.0).abs() > 1e-9) {
            let (v2, a2) = speed_graph(&mut graph, &vlabel, if audio_out { Some(alabel.as_str()) } else { None }, s, t_start, t_len, sr);
            vlabel = v2;
            if let Some(a) = a2 {
                alabel = a;
            }
        }
        let mut chain: Vec<String> = Vec::new();
        if info.video.is_some() {
            let v = info.video.as_ref().unwrap();
            if job.output.format == Format::Gif {
                let (max_fps, _) = gif_limits(job.output.quality);
                let gfps = v.fps.min(max_fps);
                chain.push(format!("fps={}", fmt_num(gfps)));
                chain.push(format!("scale={out_w}:{out_h}:flags=lanczos"));
                graph.push(format!("[{vlabel}]{},split[g1][g2]", chain.join(",")));
                graph.push("[g1]palettegen=stats_mode=diff[pal]".into());
                graph.push("[g2][pal]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle[vout]".into());
            } else {
                // Keep the source frame rate (constant) so durations and sync
                // are exact.
                chain.push(format!("fps={}/{}", v.fps_num, v.fps_den));
                if (out_w, out_h) != (src_w, src_h) {
                    chain.push(format!("scale={out_w}:{out_h}:flags=lanczos"));
                }
                chain.push("format=yuv420p".into());
                graph.push(format!("[{vlabel}]{}[vout]", chain.join(",")));
            }
        }
        if audio_out {
            let mut achain = vec![format!("aresample={sr}")];
            if job.output.format == Format::Webm {
                achain = vec!["aresample=48000".into()];
            }
            graph.push(format!("[{alabel}]{}[aout]", achain.join(",")));
        }
        if !graph.is_empty() {
            args.push("-filter_complex".into());
            args.push(graph.join(";").into());
        }
        if info.video.is_some() {
            args.extend(os(&["-map", "[vout]"]));
        }
        if audio_out {
            args.extend(os(&["-map", "[aout]"]));
        }
        let q = job.output.quality;
        let vcodec_for_estimate;
        if info.video.is_some() {
            if job.output.format == Format::Gif {
                args.extend(os(&["-loop", "0"]));
                uses_hw = false;
                vcodec_for_estimate = None;
            } else {
                let enc = choose_encoder(engine, job.output.format, out_w, out_h, ctx.force_software, job.output.encoder.as_deref())?;
                args.extend(video_codec_args(enc, q, out_w, out_h, fps, job.output.video_kbps));
                uses_hw = enc.hardware;
                vcodec_for_estimate = Some(enc.codec);
            }
        } else {
            args.push("-vn".into());
            uses_hw = false;
            vcodec_for_estimate = None;
        }
        if audio_out {
            args.extend(audio_codec_args(engine, job.output.format, q, info.audio[0].channels));
        } else {
            args.push("-an".into());
        }
        if !used.is_empty() {
            // A looping sticker is endless; the clip length decides.
            args.extend(os(&["-t", &fmt_num(out_dur)]));
        }
        quality = QualityStatement::for_reencode(q);
        estimate_bytes = match (job.output.format, vcodec_for_estimate) {
            (Format::Gif, _) => {
                let (max_fps, _) = gif_limits(q);
                estimate_gif_bytes(out_w, out_h, fps.min(max_fps), out_dur)
            }
            (_, Some(c)) => estimate_reencode_bytes(q, c, out_w, out_h, fps, out_dur, audio_out, job.output.video_kbps),
            (_, None) => (audio_kbps(q) as f64 * 125.0 * out_dur) as u64,
        };
        if job.output.format == Format::Gif && (out_dur > 15.0 || estimate_bytes > 15 * 1024 * 1024) {
            warnings.push("gif_large".into());
        }
        if job.output.format == Format::Gif {
            warnings.push("gif_colors".into());
        }
        let _ = VCodec::H264;
    }
    args.extend(container_args(job.output.format, job.output.strip_metadata));
    args.extend(os(&["-fs", &size_cap(estimate_bytes).to_string()]));
    args.push("-y".into());
    args.push(file_url(&output.partial_path));

    if let Some(parent) = out_path.parent() {
        check_disk_space(parent, estimate_bytes)?;
    }

    let step = Step {
        program: engine.ffmpeg.clone(),
        args,
        progress: ProgressSource::Ffmpeg { expected_secs: out_dur },
        weight: 1.0,
        label: if copy { "copying".into() } else { "encoding".into() },
        stall_secs: 120,
        cleanup_after: vec![],
    };
    let plan = Plan {
        steps: vec![step],
        outputs: vec![output],
        temp_dir: None,
        timeout: Duration::from_secs(1800) + Duration::from_secs_f64(out_dur * 120.0),
        sources: vec![(info.path.clone(), info.size_bytes)],
    };
    Ok(PlannedJob {
        plan,
        estimate: JobEstimate {
            quality,
            estimated_bytes: estimate_bytes,
            output_duration: out_dur,
            warnings,
            actual_cuts,
            output_width: out_w,
            output_height: out_h,
            uses_hardware: uses_hw,
        },
    })
}

/// Add speed-change filters. Returns new video and audio labels.
pub fn speed_graph(
    graph: &mut Vec<String>,
    vin: &str,
    ain: Option<&str>,
    s: &SpeedEdit,
    trim_start: f64,
    clip_len: f64,
    sample_rate: u32,
) -> (String, Option<String>) {
    let f = s.factor;
    let atempo = |keep: bool| -> String {
        if keep {
            format!("atempo={}", fmt_num(f))
        } else {
            format!("asetrate={},aresample={}", fmt_num(sample_rate as f64 * f), sample_rate)
        }
    };
    match s.range {
        None => {
            graph.push(format!("[{vin}]setpts=(PTS-STARTPTS)/{}[vspd]", fmt_num(f)));
            let a = ain.map(|a| {
                graph.push(format!("[{a}]asetpts=PTS-STARTPTS,{}[aspd]", atempo(s.keep_pitch)));
                "aspd".to_string()
            });
            ("vspd".into(), a)
        }
        Some(r) => {
            let a = (r.start - trim_start).clamp(0.0, clip_len);
            let b = (r.end - trim_start).clamp(0.0, clip_len);
            let mut segs: Vec<(f64, Option<f64>, bool)> = Vec::new();
            let min = 0.01;
            if a > min {
                segs.push((0.0, Some(a), false));
            }
            segs.push((a, if clip_len - b > min { Some(b) } else { None }, true));
            if clip_len - b > min {
                segs.push((b, None, false));
            }
            let n = segs.len();
            let vs: Vec<String> = (0..n).map(|i| format!("[vs{i}]")).collect();
            graph.push(format!("[{vin}]split={n}{}", vs.join("")));
            if let Some(ain) = ain {
                let as_: Vec<String> = (0..n).map(|i| format!("[as{i}]")).collect();
                graph.push(format!("[{ain}]asplit={n}{}", as_.join("")));
            }
            let mut cat = String::new();
            for (i, (st, en, fast)) in segs.iter().enumerate() {
                let rng = match en {
                    Some(e) => format!("start={}:end={}", fmt_num(*st), fmt_num(*e)),
                    None => format!("start={}", fmt_num(*st)),
                };
                let pts = if *fast { format!("(PTS-STARTPTS)/{}", fmt_num(f)) } else { "PTS-STARTPTS".into() };
                graph.push(format!("[vs{i}]trim={rng},setpts={pts}[vp{i}]"));
                cat.push_str(&format!("[vp{i}]"));
                if ain.is_some() {
                    let tempo = if *fast { format!(",{}", atempo(s.keep_pitch)) } else { String::new() };
                    graph.push(format!("[as{i}]atrim={rng},asetpts=PTS-STARTPTS{tempo}[ap{i}]"));
                    cat.push_str(&format!("[ap{i}]"));
                }
            }
            let has_a = ain.is_some() as u8;
            if ain.is_some() {
                graph.push(format!("{cat}concat=n={n}:v=1:a=1[vspd][aspd]"));
                ("vspd".into(), Some("aspd".into()))
            } else {
                graph.push(format!("{cat}concat=n={n}:v=1:a={has_a}[vspd]"));
                ("vspd".into(), None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        let s = |f: f64, r: Option<Range>| SpeedEdit { factor: f, range: r, keep_pitch: true };
        assert_eq!(output_duration(10.0, None, 0.0), 10.0);
        assert_eq!(output_duration(10.0, Some(&s(2.0, None)), 0.0), 5.0);
        assert_eq!(output_duration(10.0, Some(&s(0.5, None)), 0.0), 20.0);
        // 4 s of a 10 s clip at 2x: 6 + 2 = 8.
        assert_eq!(output_duration(10.0, Some(&s(2.0, Some(Range { start: 3.0, end: 7.0 }))), 0.0), 8.0);
        // Range partly outside a trimmed clip is clamped.
        assert_eq!(output_duration(4.0, Some(&s(2.0, Some(Range { start: 0.0, end: 3.0 }))), 1.0), 3.0);
    }

    #[test]
    fn range_speed_graph_shape() {
        let mut g = Vec::new();
        let s = SpeedEdit { factor: 1.5, range: Some(Range { start: 2.0, end: 4.0 }), keep_pitch: false };
        let (v, a) = speed_graph(&mut g, "0:v", Some("0:a:0"), &s, 0.0, 10.0, 44100);
        assert_eq!(v, "vspd");
        assert_eq!(a.as_deref(), Some("aspd"));
        let joined = g.join(";");
        assert!(joined.contains("split=3"));
        assert!(joined.contains("asetrate=66150,aresample=44100"));
        assert!(joined.contains("concat=n=3:v=1:a=1"));
    }
}
