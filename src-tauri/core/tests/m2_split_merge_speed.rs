//! M2: F4 merge, F5 split and trim, F6 playback speed.
mod common;
use common::*;
use framelark_core::error::ErrorCode;
use framelark_core::jobs::*;

const FRAME: f64 = 1.0 / 30.0;

fn speed_job(fx: &Fixtures, src: &std::path::Path, name: &str, s: SpeedEdit) -> framelark_core::JobResult {
    let mut j = export(src, out(fx, name, Format::Mp4, Quality::High));
    j.speed = Some(s);
    run_job(fx, JobRequest::Export(j)).unwrap()
}

#[test]
fn f6_duration_equals_source_over_speed_and_stays_in_sync() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 6.0);
    let src_v = stream_duration(&src, "video");
    let src_off = stream_duration(&src, "audio") - src_v;
    for f in [0.5, 0.7, 1.5, 2.0] {
        let r = speed_job(&fx, &src, &format!("s{f}.mp4"), SpeedEdit { factor: f, range: None, keep_pitch: true });
        let v = stream_duration(&r.outputs[0], "video");
        let a = stream_duration(&r.outputs[0], "audio");
        let want = src_v / f;
        assert!((v - want).abs() <= FRAME + 1e-3, "speed {f}: video {v} want {want}");
        // Sync: the audio/video end offset must stay within 40 ms of what the
        // source already had. Part of that offset is AAC encoder padding,
        // which does not scale with speed and differs between FFmpeg builds,
        // so accept the source offset either scaled or unscaled.
        let off = a - v;
        let ok = (off - src_off / f).abs() <= 0.040 || (off - src_off).abs() <= 0.040;
        assert!(ok, "speed {f}: audio {a} vs video {v} out of sync (source offset {src_off})");
        assert_eq!(r.estimate.quality, QualityStatement::HighQuality, "speed change always re-encodes");
    }
}

#[test]
fn f6_pitch_off_range_and_no_audio() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 6.0);
    let r = speed_job(&fx, &src, "nopitch.mp4", SpeedEdit { factor: 2.0, range: None, keep_pitch: false });
    let v = stream_duration(&r.outputs[0], "video");
    assert!((v - 3.0).abs() <= FRAME + 1e-3);
    assert!((stream_duration(&r.outputs[0], "audio") - v).abs() <= 0.040);
    // Only 2 s–4 s at 2x: 6 - 2 + 1 = 5 s.
    let r = speed_job(&fx, &src, "range.mp4", SpeedEdit { factor: 2.0, range: Some(Range { start: 2.0, end: 4.0 }), keep_pitch: true });
    let v = stream_duration(&r.outputs[0], "video");
    assert!((v - 5.0).abs() <= 2.0 * FRAME, "range video {v}");
    assert!((stream_duration(&r.outputs[0], "audio") - v).abs() <= 0.040);
    let silent = fx.custom("silent.mp4", "testsrc2=s=160x120:r=30:d=4", false, &["-c:v", "libx264"]);
    let r = speed_job(&fx, &silent, "silent-fast.mp4", SpeedEdit { factor: 1.6, range: None, keep_pitch: true });
    assert!((stream_duration(&r.outputs[0], "video") - 2.5).abs() <= FRAME + 1e-3);
}

#[test]
fn f6_speed_on_trimmed_clip() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 6.0);
    let mut j = export(&src, out(&fx, "trim-speed.mp4", Format::Mp4, Quality::High));
    j.trim = Some(Range { start: 1.0, end: 5.0 });
    j.speed = Some(SpeedEdit { factor: 0.5, range: None, keep_pitch: true });
    let r = run_job(&fx, JobRequest::Export(j)).unwrap();
    let v = stream_duration(&r.outputs[0], "video");
    assert!((v - 8.0).abs() <= FRAME + 1e-3, "{v}");
}

#[test]
fn f6_out_of_range_rejected() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 1.0);
    for (f, code) in [(0.49, ErrorCode::SpeedOutOfRange), (2.01, ErrorCode::SpeedOutOfRange), (3.0, ErrorCode::SpeedOutOfRange), (1.25, ErrorCode::SpeedBadStep)] {
        let mut j = export(&src, out(&fx, "x.mp4", Format::Mp4, Quality::High));
        j.speed = Some(SpeedEdit { factor: f, range: None, keep_pitch: true });
        assert_eq!(run_job(&fx, JobRequest::Export(j)).unwrap_err().code, code, "{f}");
    }
    assert!(!fx.path("x.mp4").exists());
}

#[test]
fn f6_sync_over_ten_minutes() {
    // The brief: within 40 ms over a 10-minute clip. Low resolution keeps it
    // quick.
    let fx = Fixtures::new();
    let src = fx.custom("long.mp4", "testsrc2=s=128x72:r=30:d=600", true, &["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    let src_off = stream_duration(&src, "audio") - stream_duration(&src, "video");
    for f in [0.5, 1.5] {
        let mut j = export(&src, out(&fx, &format!("long{f}.mp4"), Format::Mp4, Quality::Small));
        j.speed = Some(SpeedEdit { factor: f, range: None, keep_pitch: true });
        j.output.encoder = Some("software".into());
        let r = run_job(&fx, JobRequest::Export(j)).unwrap();
        let v = stream_duration(&r.outputs[0], "video");
        let a = stream_duration(&r.outputs[0], "audio");
        assert!((v - 600.0 / f).abs() <= FRAME + 1e-3, "speed {f}: {v}");
        assert!(((a - v) - src_off / f).abs() <= 0.040, "speed {f}: audio {a} video {v} (source offset {src_off})");
    }
}

#[test]
fn f5_exact_trim_is_frame_accurate() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 5.0);
    let mut j = export(&src, out(&fx, "trim.mp4", Format::Mp4, Quality::Original));
    j.trim = Some(Range { start: 1.1, end: 3.3 });
    let r = run_job(&fx, JobRequest::Export(j)).unwrap();
    assert_eq!(r.estimate.quality, QualityStatement::HighQuality, "exact cut re-encodes and says so");
    let v = stream_duration(&r.outputs[0], "video");
    assert!((v - 2.2).abs() <= FRAME + 1e-3, "{v}");
}

#[test]
fn f5_fast_trim_snaps_to_keyframe_and_copies() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 5.0); // keyframe every 1 s
    let mut j = export(&src, out(&fx, "fast.mp4", Format::Mp4, Quality::Original));
    j.trim = Some(Range { start: 1.5, end: 4.0 });
    j.fast_cut = true;
    let r = run_job(&fx, JobRequest::Export(j)).unwrap();
    assert_eq!(r.estimate.quality, QualityStatement::NoReencode);
    assert!((r.estimate.actual_cuts[0] - 1.0).abs() < 1e-3, "{:?}", r.estimate.actual_cuts);
    assert!(r.estimate.warnings.contains(&"fast_cut_keyframe".into()));
    let v = stream_duration(&r.outputs[0], "video");
    // Fast cuts copy whole packets, so the end can run a few frames past the
    // requested point (B-frame reordering); the UI labels this mode.
    assert!((3.0 - FRAME..=3.0 + 6.0 * FRAME).contains(&v), "{v}");
}

fn split(fx: &Fixtures, src: &std::path::Path, mode: SplitMode, fast: bool, q: Quality, base: &str) -> framelark_core::error::Result<framelark_core::JobResult> {
    run_job(
        fx,
        JobRequest::Split(SplitJob {
            source: src.to_path_buf(),
            mode,
            fast_cut: fast,
            output_folder: fx.dir.path().to_path_buf(),
            base_name: base.into(),
            format: Format::Mp4,
            quality: q,
            strip_metadata: true,
            overwrite_confirmed: false,
        }),
    )
}

#[test]
fn f5_split_parts_add_up_exact_and_fast() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 6.0);
    let total = stream_duration(&src, "video");
    let r = split(&fx, &src, SplitMode::EqualParts { count: 3 }, false, Quality::High, "exact").unwrap();
    assert_eq!(r.outputs.len(), 3);
    let sum: f64 = r.outputs.iter().map(|p| stream_duration(p, "video")).sum();
    assert!((sum - total).abs() <= 3.0 * FRAME, "exact sum {sum} vs {total}");
    assert!(fx.path("exact part 1.mp4").exists() && fx.path("exact part 3.mp4").exists());

    let r = split(&fx, &src, SplitMode::AtTimes { times: vec![2.4, 4.2] }, true, Quality::Original, "fast 100%").unwrap();
    assert_eq!(r.estimate.quality, QualityStatement::NoReencode);
    assert_eq!(r.outputs.len(), 3);
    assert_eq!(r.estimate.actual_cuts, vec![0.0, 3.0, 5.0, 6.0]);
    let sum: f64 = r.outputs.iter().map(|p| stream_duration(p, "video")).sum();
    assert!((sum - total).abs() <= FRAME, "fast sum {sum} vs {total}");
    assert!(fx.path("fast 100% part 2.mp4").exists());
    assert!(no_partials(fx.dir.path()));
}

#[test]
fn f5_zero_length_parts_rejected() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 3.0);
    let e = split(&fx, &src, SplitMode::AtTimes { times: vec![0.0] }, false, Quality::High, "z").unwrap_err();
    assert_eq!(e.code, ErrorCode::ZeroLengthPart);
    // Two fast cuts in the same GOP land on the same keyframe.
    let e = split(&fx, &src, SplitMode::AtTimes { times: vec![1.2, 1.4] }, true, Quality::Original, "z").unwrap_err();
    assert_eq!(e.code, ErrorCode::ZeroLengthPart);
    assert!(!fx.path("z part 1.mp4").exists());
}

fn merge(fx: &Fixtures, clips: Vec<std::path::PathBuf>, fit: Fit, q: Quality, name: &str) -> framelark_core::error::Result<framelark_core::JobResult> {
    run_job(fx, JobRequest::Merge(MergeJob { clips, target: None, fit, output: out(fx, name, Format::Mp4, q) }))
}

#[test]
fn f4_matching_clips_join_by_copy() {
    let fx = Fixtures::new();
    let a = fx.basic("a.mp4", 2.0);
    let b = fx.basic("it's b.mp4", 3.0);
    let r = merge(&fx, vec![a.clone(), b.clone()], Fit::Letterbox, Quality::Original, "joined.mp4").unwrap();
    assert_eq!(r.estimate.quality, QualityStatement::NoReencode);
    let want = stream_duration(&a, "video") + stream_duration(&b, "video");
    assert!((stream_duration(&r.outputs[0], "video") - want).abs() <= 2.0 * FRAME);
}

#[test]
fn f4_mismatched_clips_matched_to_first() {
    let fx = Fixtures::new();
    let a = fx.basic("a.mp4", 2.0); // 320x240 30fps with audio
    let b = fx.custom("b.mp4", "testsrc2=s=640x360:r=25:d=2", false, &["-c:v", "libx264"]); // 16:9, 25 fps, silent
    let c = fx.custom("c.mkv", "testsrc2=s=240x320:r=24:d=1", true, &["-c:v", "libvpx-vp9", "-c:a", "libopus"]); // portrait
    for fit in [Fit::Letterbox, Fit::Crop] {
        let r = merge(&fx, vec![a.clone(), b.clone(), c.clone()], fit, Quality::High, &format!("mixed-{fit:?}.mp4")).unwrap();
        assert_eq!(r.estimate.quality, QualityStatement::HighQuality);
        let o = &r.outputs[0];
        assert_eq!(video_size(o), (320, 240));
        assert!(has_audio(o));
        let v = stream_duration(o, "video");
        assert!((v - 5.0).abs() <= 0.15, "{fit:?}: {v}");
        assert!((stream_duration(o, "audio") - v).abs() <= 0.1, "{fit:?}: sync");
    }
    // Letterbox: the top-left of the 16:9 clip's frame is black bars.
    let r = framelark_core::probe::probe(engine(), &fx.path("mixed-Letterbox.mp4")).unwrap();
    assert!(r.duration > 4.8);
    assert!(close(pixel(&fx.path("mixed-Letterbox.mp4"), 3.0, 5, 5), [0, 0, 0], 20));
}

#[test]
fn f4_needs_two_clips_and_handles_many() {
    let fx = Fixtures::new();
    let a = fx.custom("a.mp4", "testsrc2=s=64x48:r=10:d=0.5", true, &["-c:v", "libx264", "-c:a", "aac"]);
    assert_eq!(merge(&fx, vec![a.clone()], Fit::Letterbox, Quality::Original, "one.mp4").unwrap_err().code, ErrorCode::TooFewClips);
    let many: Vec<_> = (0..55).map(|_| a.clone()).collect();
    let r = merge(&fx, many.clone(), Fit::Letterbox, Quality::Original, "many-copy.mp4").unwrap();
    let d = format_duration(&r.outputs[0]);
    assert!((d - 27.5).abs() < 0.6, "{d}");
    let r = merge(&fx, many, Fit::Letterbox, Quality::Small, "many-encode.mp4").unwrap();
    assert!((format_duration(&r.outputs[0]) - 27.5).abs() < 0.8);
}
