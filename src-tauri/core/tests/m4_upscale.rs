//! M4: F3 upscale, fast and AI mode, fallback and cancel.
mod common;
use common::*;
use framelark_core::engine::Engine;
use framelark_core::error::ErrorCode;
use framelark_core::jobs::*;
use framelark_core::runner::{CancelToken, Progress};
use framelark_core::{execute, upscale};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn fake_engine(script: &str) -> Engine {
    let mut e = engine().clone();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_upscaler");
    e.upscaler = Some(dir.join(script));
    e.models_dir = Some(dir.clone());
    e.caps.upscaler_available = true;
    e
}

fn job(fx: &Fixtures, src: &Path, t: UpscaleTarget, mode: UpscaleMode, name: &str) -> JobRequest {
    JobRequest::Upscale(UpscaleJob { source: src.to_path_buf(), target: t, mode, output: out(fx, name, Format::Mp4, Quality::High) })
}

fn run_with(e: &Engine, fx: &Fixtures, req: JobRequest) -> framelark_core::error::Result<framelark_core::JobResult> {
    let c = ctx(fx);
    execute(e, &req, &c, &CancelToken::new(), &|_p: Progress| {}, None)
}

fn tiny(fx: &Fixtures) -> PathBuf {
    fx.custom("tiny.mp4", "testsrc2=s=160x90:r=10:d=0.5", true, &["-c:v", "libx264", "-c:a", "aac"])
}

#[test]
fn every_target_gives_exact_resolution() {
    let fx = Fixtures::new();
    let src = tiny(&fx);
    for (t, size) in [
        (UpscaleTarget::P720, (1280, 720)),
        (UpscaleTarget::P1080, (1920, 1080)),
        (UpscaleTarget::K4, (3840, 2160)),
        (UpscaleTarget::K5, (5120, 2880)),
        (UpscaleTarget::K8, (7680, 4320)),
    ] {
        let mut j = job(&fx, &src, t, UpscaleMode::Fast, &format!("{t:?}.mp4"));
        if let JobRequest::Upscale(u) = &mut j {
            u.output.quality = Quality::Small;
        }
        let r = match run_job(&fx, j) {
            // Machines whose H.264/HEVC encoders stop at 4096 pixels (e.g. a
            // Windows VM with only Media Foundation) get the clear NoEncoder
            // error for MP4; MKV then works through VP9.
            Err(e) if e.code == ErrorCode::NoEncoder && size.0 > 4096 => {
                let mut j = job(&fx, &src, t, UpscaleMode::Fast, &format!("{t:?}.mkv"));
                if let JobRequest::Upscale(u) = &mut j {
                    u.output.quality = Quality::Small;
                    u.output.format = Format::Mkv;
                }
                run_job(&fx, j).unwrap()
            }
            r => r.unwrap(),
        };
        assert_eq!(video_size(&r.outputs[0]), size, "{t:?}");
        assert_ne!(r.estimate.quality, QualityStatement::NoReencode);
        if t.is_very_large() {
            assert!(r.estimate.warnings.contains(&"very_large_upscale".into()));
        }
        assert!(has_audio(&r.outputs[0]));
    }
}

#[test]
fn only_larger_targets_allowed() {
    let fx = Fixtures::new();
    let src = fx.custom("hd.mp4", "testsrc2=s=1920x1080:r=10:d=0.3", false, &["-c:v", "libx264"]);
    assert_eq!(upscale::available_targets(1920, 1080), vec![UpscaleTarget::K4, UpscaleTarget::K5, UpscaleTarget::K8]);
    let e = run_job(&fx, job(&fx, &src, UpscaleTarget::P1080, UpscaleMode::Fast, "x.mp4")).unwrap_err();
    assert_eq!(e.code, ErrorCode::UpscaleTargetNotLarger);
}

#[test]
#[cfg_attr(windows, ignore = "the upscaler test doubles are shell scripts; Windows AI path is in MANUAL_TEST.md")]
fn ai_mode_chunked_pipeline() {
    std::env::set_var("FRAMELARK_UPSCALE_CHUNK", "2");
    let fx = Fixtures::new();
    let src = fx.custom("ai.mp4", "testsrc2=s=160x90:r=10:d=1", true, &["-c:v", "libx264", "-c:a", "aac"]);
    let e = fake_engine("ok.sh");
    let seen = std::sync::Mutex::new(Vec::new());
    let r = execute(&e, &job(&fx, &src, UpscaleTarget::P720, UpscaleMode::Ai, "ai-big.mp4"), &ctx(&fx), &CancelToken::new(), &|p: Progress| seen.lock().unwrap().push(p), None).unwrap();
    assert!(!r.fell_back_to_fast);
    // The UI is told "part n of N" (chunks), not the raw step count.
    let seen = seen.into_inner().unwrap();
    let up: Vec<_> = seen.iter().filter(|p| p.label == "upscaling").collect();
    let parts = up.first().and_then(|p| p.parts).expect("parts reported");
    assert!(parts >= 1, "chunked into {parts}");
    assert!(up.iter().all(|p| p.parts == Some(parts)), "{up:?}");
    assert_eq!(up.last().and_then(|p| p.part), Some(parts));
    assert_eq!(up.last().map(|p| p.steps), Some(parts * 3 + 1));
    assert!(seen.iter().filter(|p| p.label == "joining").all(|p| p.part.is_none()));
    assert_eq!(video_size(&r.outputs[0]), (1280, 720));
    let v = stream_duration(&r.outputs[0], "video");
    assert!((v - 1.0).abs() <= 0.11, "{v}");
    assert!(has_audio(&r.outputs[0]));
    assert!(no_partials(fx.dir.path()));
}

#[test]
#[cfg_attr(windows, ignore = "the upscaler test doubles are shell scripts; Windows AI path is in MANUAL_TEST.md")]
fn ai_falls_back_to_fast_without_gpu() {
    let fx = Fixtures::new();
    let src = tiny(&fx);
    let e = fake_engine("no_gpu.sh");
    let r = run_with(&e, &fx, job(&fx, &src, UpscaleTarget::P720, UpscaleMode::Ai, "fb.mp4")).unwrap();
    assert!(r.fell_back_to_fast, "must say it used fast mode");
    assert_eq!(video_size(&r.outputs[0]), (1280, 720));
    // And with no upscaler bundled at all, planning picks fast mode up front.
    let mut none = engine().clone();
    none.caps.upscaler_available = false;
    let r = run_with(&none, &fx, job(&fx, &src, UpscaleTarget::P720, UpscaleMode::Ai, "fb2.mp4")).unwrap();
    assert!(r.estimate.warnings.contains(&"ai_unavailable_fast_used".into()));
}

#[test]
#[cfg_attr(windows, ignore = "the upscaler test doubles are shell scripts; Windows AI path is in MANUAL_TEST.md")]
fn cancel_mid_job_is_fast_and_leaves_nothing() {
    let fx = Fixtures::new();
    let src = fx.custom("c.mp4", "testsrc2=s=160x90:r=10:d=3", false, &["-c:v", "libx264"]);
    let e = fake_engine("slow.sh");
    let c = ctx(&fx);
    let cancel = CancelToken::new();
    let cc = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        cc.cancel();
        Instant::now()
    });
    let req = job(&fx, &src, UpscaleTarget::P1080, UpscaleMode::Ai, "cancel.mp4");
    let res = execute(&e, &req, &c, &cancel, &|_p: Progress| {}, None);
    let cancelled_at = t.join().unwrap();
    assert_eq!(res.unwrap_err().code, ErrorCode::Cancelled);
    assert!(cancelled_at.elapsed() < Duration::from_secs(2), "cancel took {:?}", cancelled_at.elapsed());
    assert!(!fx.path("cancel.mp4").exists());
    assert!(no_partials(fx.dir.path()));
    assert!(!c.temp_dir.exists(), "temp frames removed");
}

#[test]
#[cfg_attr(windows, ignore = "the upscaler test doubles are shell scripts; Windows AI path is in MANUAL_TEST.md")]
fn before_after_preview() {
    let fx = Fixtures::new();
    let src = fx.custom("p.mp4", "testsrc2=s=320x180:r=10:d=1", false, &["-c:v", "libx264"]);
    let info = framelark_core::probe::probe(engine(), &src).unwrap();
    let e = fake_engine("ok.sh");
    let (orig, fast, ai) = upscale::preview(&e, &info, 0.5, UpscaleTarget::P1080, &fx.path("prev")).unwrap();
    assert!(orig.is_file() && fast.is_file());
    assert!(ai.unwrap().is_file());
}

#[test]
#[ignore = "needs the real Real-ESRGAN binary and a Vulkan/Metal GPU; run `make test-ai` on a machine with a GPU"]
fn ai_is_sharper_than_plain_scaling() {
    let fx = Fixtures::new();
    let src = fx.custom("s.mp4", "testsrc2=s=320x180:r=10:d=1", false, &["-c:v", "libx264"]);
    let mut e = Engine::locate(None).unwrap();
    e.detect_capabilities().unwrap();
    assert!(upscale::self_test(&e, &fx.path("st")), "AI upscaler not usable here");
    e.caps.upscaler_available = true;
    let ai = run_with(&e, &fx, job(&fx, &src, UpscaleTarget::P720, UpscaleMode::Ai, "ai.mp4")).unwrap();
    let fast = run_with(&e, &fx, job(&fx, &src, UpscaleTarget::P720, UpscaleMode::Fast, "fast.mp4")).unwrap();
    assert!(!ai.fell_back_to_fast);
    assert!(sharpness(&ai.outputs[0]) > sharpness(&fast.outputs[0]));
}

/// Mean edge strength (Sobel) of the middle frame.
fn sharpness(p: &Path) -> f64 {
    let o = std::process::Command::new(&engine().ffmpeg)
        .args(["-v", "error", "-ss", "0.5", "-i"])
        .arg(p)
        .args(["-frames:v", "1", "-vf", "format=gray,sobel,signalstats,metadata=print:key=lavfi.signalstats.YAVG", "-f", "null", "-"])
        .output()
        .unwrap();
    let e = String::from_utf8_lossy(&o.stderr);
    e.lines().filter_map(|l| l.split("YAVG=").nth(1)).next().and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
}
