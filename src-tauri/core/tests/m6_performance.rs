//! Performance budgets. Numbers are generous so they hold on a modest
//! laptop and on CI runners; the measured times are written to
//! tests/reports/perf.json so a slowdown is visible between runs.
mod common;
use common::*;
use framelark_core::jobs::*;
use framelark_core::probe::probe;
use std::time::{Duration, Instant};

fn record(results: &mut Vec<(String, f64, f64)>, name: &str, took: Duration, budget: f64) {
    let s = took.as_secs_f64();
    println!("{name}: {s:.2}s (budget {budget}s)");
    results.push((name.to_string(), s, budget));
}

#[test]
fn performance_budgets() {
    let fx = Fixtures::new();
    let mut results = Vec::new();
    // 60 s of 1080p30, keyframe every 2 s.
    let src = fx.custom(
        "hd.mp4",
        "testsrc2=s=1920x1080:r=30:d=60",
        true,
        &["-c:v", "libx264", "-preset", "ultrafast", "-g", "60", "-pix_fmt", "yuv420p", "-c:a", "aac"],
    );

    let t = Instant::now();
    let info = probe(engine(), &src).unwrap();
    record(&mut results, "probe 60 s 1080p", t.elapsed(), 2.0);
    assert!(info.duration > 59.0);

    let t = Instant::now();
    let r = run_job(&fx, JobRequest::Export(export(&src, out(&fx, "copy.mkv", Format::Mkv, Quality::Original)))).unwrap();
    record(&mut results, "keep-quality convert 60 s 1080p", t.elapsed(), 10.0);
    assert_eq!(r.estimate.quality, QualityStatement::NoReencode);

    let mut job = export(&src, out(&fx, "fast-trim.mp4", Format::Mp4, Quality::Original));
    job.trim = Some(Range { start: 10.0, end: 20.0 });
    job.fast_cut = true;
    let t = Instant::now();
    run_job(&fx, JobRequest::Export(job)).unwrap();
    record(&mut results, "fast trim 10 s of 1080p", t.elapsed(), 5.0);

    let mut job = export(&src, out(&fx, "small.mp4", Format::Mp4, Quality::Small));
    job.trim = Some(Range { start: 0.0, end: 10.0 });
    let t = Instant::now();
    run_job(&fx, JobRequest::Export(job)).unwrap();
    record(&mut results, "re-encode 10 s of 1080p (Small)", t.elapsed(), 60.0);

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reports");
    let _ = std::fs::create_dir_all(&dir);
    let json: Vec<_> = results
        .iter()
        .map(|(n, s, b)| serde_json::json!({"name": n, "seconds": s, "budget_seconds": b, "ok": s <= b}))
        .collect();
    let _ = std::fs::write(dir.join("perf.json"), serde_json::to_string_pretty(&json).unwrap());
    for (n, s, b) in &results {
        assert!(s <= b, "{n} took {s:.2}s, budget {b}s");
    }
}
