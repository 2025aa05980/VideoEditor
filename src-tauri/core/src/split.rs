//! F5: split one clip into parts, at chosen times or into equal parts.
//! Exact cuts re-encode each part from the exact frame. Fast cuts copy the
//! streams and land on the first keyframe at or after each requested time.

use crate::engine::{file_url, input_args, os, Engine, InputKind};
use crate::error::{AppError, ErrorCode, Result};
use crate::export::{plan_export, PlannedJob};
use crate::jobs::*;
use crate::probe::{self, MediaInfo};
use crate::runner::{ffmpeg_prelude, OutputFile, Plan, ProgressSource, Step};
use crate::validate::{validate_output, OutputCheck};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MAX_PARTS: usize = 100;

pub fn validate_base_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty()
        || n.len() > 200
        || n.starts_with('.')
        || n.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(AppError::with(ErrorCode::PathInvalid, "name"));
    }
    Ok(n.to_string())
}

/// Requested cut points (excluding 0 and the end), sorted and checked.
pub fn cut_points(mode: &SplitMode, duration: f64, frame: f64) -> Result<Vec<f64>> {
    let mut cuts: Vec<f64> = match mode {
        SplitMode::EqualParts { count } => {
            let c = *count as usize;
            if !(2..=MAX_PARTS).contains(&c) {
                return Err(AppError::with(ErrorCode::RangeInvalid, "parts"));
            }
            (1..c).map(|i| duration * i as f64 / c as f64).collect()
        }
        SplitMode::AtTimes { times } => {
            if times.is_empty() || times.len() >= MAX_PARTS {
                return Err(AppError::with(ErrorCode::RangeInvalid, "times"));
            }
            times.clone()
        }
    };
    if cuts.iter().any(|t| !t.is_finite()) {
        return Err(AppError::new(ErrorCode::RangeInvalid));
    }
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    check_parts(&cuts, duration, frame)?;
    Ok(cuts)
}

/// Every part must be at least one frame long.
pub fn check_parts(cuts: &[f64], duration: f64, frame: f64) -> Result<()> {
    let mut prev = 0.0;
    for &c in cuts.iter().chain(std::iter::once(&duration)) {
        if c - prev < frame * 0.999 {
            return Err(AppError::new(ErrorCode::ZeroLengthPart));
        }
        prev = c;
    }
    Ok(())
}

/// First keyframe at or after each cut.
pub fn snap_forward(cuts: &[f64], keyframes: &[f64]) -> Vec<f64> {
    cuts.iter()
        .filter_map(|&c| keyframes.iter().copied().find(|k| *k >= c - 1e-3))
        .collect()
}

fn part_path(folder: &Path, base: &str, i: usize, ext: &str) -> PathBuf {
    folder.join(format!("{base} part {i}.{ext}"))
}

pub fn plan_split(engine: &Engine, info: &MediaInfo, job: &SplitJob, ctx: &JobContext) -> Result<PlannedJob> {
    let base = validate_base_name(&job.base_name)?;
    let frame = info.frame_duration();
    let cuts = cut_points(&job.mode, info.duration, frame)?;
    let copy_ok = job.fast_cut
        && job.quality == Quality::Original
        && info.video.as_ref().is_some_and(|v| job.format.accepts_video(&v.codec))
        && info.audio.iter().all(|a| job.format.accepts_audio(&a.codec));
    let mut warnings = Vec::new();
    if job.fast_cut && !copy_ok {
        warnings.push("fast_cut_unavailable".into());
    }

    if copy_ok {
        let kf = probe::keyframes(engine, &info.path)?;
        let mut snapped = snap_forward(&cuts, &kf);
        snapped.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        snapped.retain(|t| *t > 1e-6 && *t < info.duration - frame * 0.5);
        if snapped.len() != cuts.len() {
            // Two cuts landed on the same keyframe, or one fell past the end.
            return Err(AppError::with(ErrorCode::ZeroLengthPart, "keyframes"));
        }
        check_parts(&snapped, info.duration, frame)?;
        let n = snapped.len() + 1;
        let sources = vec![info.path.clone()];
        let mut outputs = Vec::new();
        for i in 1..=n {
            let p = validate_output(
                &part_path(&job.output_folder, &base, i, job.format.ext()),
                &OutputCheck {
                    sources: &sources,
                    allowed_folder: ctx.allowed_output_folder.as_deref(),
                    overwrite_confirmed: job.overwrite_confirmed,
                    extension: Some(job.format.ext()),
                },
            )?;
            outputs.push(OutputFile::for_final(&p, &ctx.job_id));
        }
        // The segment muxer numbers files itself; give it a pattern that maps
        // onto our partial names. '%' in the name is escaped.
        let folder = outputs[0].final_path.parent().unwrap().to_path_buf();
        let esc = base.replace('%', "%%");
        let pattern = folder.join(format!(".{esc} part %d.{}.{}.part", job.format.ext(), ctx.job_id));
        for (i, o) in outputs.iter_mut().enumerate() {
            o.partial_path = folder.join(format!(".{base} part {}.{}.{}.part", i + 1, job.format.ext(), ctx.job_id));
        }
        let mut args = ffmpeg_prelude();
        args.extend(input_args(&info.path, InputKind::Video));
        args.extend(os(&["-map", "0:v:0", "-map", "0:a?", "-c", "copy"]));
        args.extend(container_args(job.format, job.strip_metadata).into_iter().take_while(|a| a != "-f"));
        let times: Vec<String> = snapped.iter().map(|t| fmt_num(*t)).collect();
        args.extend(os(&[
            "-f", "segment", "-segment_format", job.format.muxer(), "-segment_times", &times.join(","),
            "-segment_start_number", "1", "-reset_timestamps", "1", "-break_non_keyframes", "0",
            "-segment_time_delta", &fmt_num(frame * 0.5),
        ]));
        if matches!(job.format, Format::Mp4 | Format::Mov) {
            args.extend(os(&["-segment_format_options", "movflags=+faststart"]));
        }
        args.push("-y".into());
        args.push(file_url(&pattern));
        let mut cuts_out = vec![0.0];
        cuts_out.extend(snapped.iter().copied());
        cuts_out.push(info.duration);
        warnings.push("fast_cut_keyframe".into());
        if let Some(parent) = outputs[0].final_path.parent() {
            check_disk_space(parent, info.size_bytes)?;
        }
        let v = info.video()?;
        return Ok(PlannedJob {
            plan: Plan {
                steps: vec![Step {
                    program: engine.ffmpeg.clone(),
                    args,
                    progress: ProgressSource::Ffmpeg { expected_secs: info.duration },
                    weight: 1.0,
                    label: "splitting".into(),
                    stall_secs: 120,
                    cleanup_after: vec![],
                    part: None,
                }],
                outputs,
                temp_dir: None,
                timeout: Duration::from_secs(3600) + Duration::from_secs_f64(info.duration * 10.0),
                sources: vec![(info.path.clone(), info.size_bytes)],
            },
            estimate: JobEstimate {
                quality: QualityStatement::NoReencode,
                estimated_bytes: info.size_bytes,
                output_duration: info.duration,
                warnings,
                actual_cuts: cuts_out,
                output_width: v.width,
                output_height: v.height,
                uses_hardware: false,
            },
        });
    }

    // Exact cuts: one export per part.
    let mut bounds = vec![0.0];
    bounds.extend(cuts.iter().copied());
    bounds.push(info.duration);
    let mut steps = Vec::new();
    let mut outputs = Vec::new();
    let mut total_bytes = 0;
    let mut first_est: Option<JobEstimate> = None;
    let mut uses_hw = false;
    for i in 0..bounds.len() - 1 {
        let ej = ExportJob {
            source: info.path.clone(),
            trim: Some(Range { start: bounds[i], end: bounds[i + 1] }),
            speed: None,
            overlays: vec![],
            fast_cut: false,
            output: OutputSettings {
                path: part_path(&job.output_folder, &base, i + 1, job.format.ext()),
                format: job.format,
                // "Original" with exact cuts must re-encode; use the
                // near-lossless setting.
                quality: job.quality,
                max_short_side: None,
                strip_metadata: job.strip_metadata,
                overwrite_confirmed: job.overwrite_confirmed,
                encoder: None,
                video_kbps: None,
            },
        };
        let mut p = plan_export(engine, info, &ej, ctx)?;
        // A trimmed export with quality Original but no fast cut re-encodes.
        let mut step = p.plan.steps.remove(0);
        step.weight = bounds[i + 1] - bounds[i];
        step.label = "splitting".into();
        steps.push(step);
        outputs.extend(p.plan.outputs);
        total_bytes += p.estimate.estimated_bytes;
        uses_hw |= p.estimate.uses_hardware;
        first_est.get_or_insert(p.estimate);
    }
    let e = first_est.unwrap();
    Ok(PlannedJob {
        plan: Plan {
            steps,
            outputs,
            temp_dir: None,
            timeout: Duration::from_secs(3600) + Duration::from_secs_f64(info.duration * 120.0),
            sources: vec![(info.path.clone(), info.size_bytes)],
        },
        estimate: JobEstimate {
            quality: if e.quality == QualityStatement::NoReencode { QualityStatement::HighQuality } else { e.quality },
            estimated_bytes: total_bytes,
            output_duration: info.duration,
            warnings,
            actual_cuts: bounds,
            output_width: e.output_width,
            output_height: e.output_height,
            uses_hardware: uses_hw,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_parts() {
        let c = cut_points(&SplitMode::EqualParts { count: 4 }, 8.0, 1.0 / 30.0).unwrap();
        assert_eq!(c, vec![2.0, 4.0, 6.0]);
        assert!(cut_points(&SplitMode::EqualParts { count: 1 }, 8.0, 0.03).is_err());
    }

    #[test]
    fn zero_length_parts_rejected() {
        let f = 1.0 / 30.0;
        assert_eq!(cut_points(&SplitMode::AtTimes { times: vec![0.0] }, 5.0, f).unwrap_err().code, ErrorCode::ZeroLengthPart);
        assert_eq!(cut_points(&SplitMode::AtTimes { times: vec![5.0] }, 5.0, f).unwrap_err().code, ErrorCode::ZeroLengthPart);
        assert_eq!(cut_points(&SplitMode::AtTimes { times: vec![2.0, 2.0] }, 5.0, f).unwrap_err().code, ErrorCode::ZeroLengthPart);
        assert!(cut_points(&SplitMode::AtTimes { times: vec![3.0, 1.0] }, 5.0, f).is_ok());
    }

    #[test]
    fn snapping() {
        assert_eq!(snap_forward(&[1.2, 3.0], &[0.0, 2.0, 3.0, 4.0]), vec![2.0, 3.0]);
    }

    #[test]
    fn base_names() {
        assert!(validate_base_name("my clip ünï 名前").is_ok());
        assert!(validate_base_name("../x").is_err());
        assert!(validate_base_name("a/b").is_err());
        assert!(validate_base_name(" ").is_err());
        assert!(validate_base_name("a\nb").is_err());
    }
}
