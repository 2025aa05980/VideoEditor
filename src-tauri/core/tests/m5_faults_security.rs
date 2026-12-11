//! M5 (core part): negative, fault-injection and hostile-input tests.
mod common;
use common::*;
use framelark_core::error::ErrorCode;
use framelark_core::jobs::*;
use framelark_core::probe::probe;
use framelark_core::runner::{CancelToken, Journal, Progress};
use std::time::Duration;

const HOSTILE: &[&str] = &[
    "; rm -rf ~.mp4",
    "$(touch PWNED).mp4",
    "`touch PWNED`.mp4",
    "it's \"quoted\".mp4",
    "-i.mp4",
    "-f lavfi.mp4",
    "[0:v]scale=1:1;drawtext=text=x[v].mp4",
    "a,b;c'd=e\\f.mp4",
    "concat:x|y.mp4",
    "http:example.mp4",
    "%d %s %n.mp4",
    "名前 ünïcødé 😀.mp4",
];

#[test]
fn hostile_file_names_are_plain_data() {
    let fx = Fixtures::new();
    let base = fx.basic("base.mp4", 1.0);
    // Windows forbids some of these characters in file names outright.
    let usable = HOSTILE.iter().filter(|n| !cfg!(windows) || !n.contains(['<', '>', ':', '"', '|', '?', '*', '\\']));
    for (i, name) in usable.enumerate() {
        let src = fx.path(name);
        std::fs::copy(&base, &src).unwrap();
        let m = probe(engine(), &src).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(m.duration > 0.5);
        // Use the hostile name for the output too.
        let out_name = format!("out{i} {name}");
        let mut j = export(&src, out(&fx, &out_name, Format::Mp4, Quality::High));
        j.speed = Some(SpeedEdit { factor: 1.5, range: None, keep_pitch: true });
        let r = run_job(&fx, JobRequest::Export(j)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(same_path(&r.outputs[0], &fx.path(&out_name)), "{:?}", r.outputs[0]);
        // Merge goes through a concat list, which has its own quoting.
        let r = run_job(&fx, JobRequest::Merge(MergeJob {
            clips: vec![src.clone(), base.clone()],
            target: None,
            fit: Fit::Letterbox,
            output: out(&fx, &format!("merged{i}.mp4"), Format::Mp4, Quality::Original),
        }));
        r.unwrap_or_else(|e| panic!("merge {name}: {e}"));
    }
    assert!(!fx.path("PWNED").exists() && !std::path::Path::new("PWNED").exists());
    assert!(no_partials(fx.dir.path()));
}

#[test]
fn names_with_newlines_and_relative_paths_rejected() {
    let fx = Fixtures::new();
    let base = fx.basic("base.mp4", 1.0);
    #[cfg(unix)]
    {
        let nl = fx.path("bad\nname.mp4");
        std::fs::copy(&base, &nl).unwrap();
        assert_eq!(probe(engine(), &nl).unwrap_err().code, ErrorCode::PathInvalid);
    }
    assert_eq!(probe(engine(), std::path::Path::new("base.mp4")).unwrap_err().code, ErrorCode::PathInvalid);
    let trav = fx.dir.path().join("x/../base.mp4");
    assert_eq!(probe(engine(), &trav).unwrap_err().code, ErrorCode::PathInvalid);
    let j = export(&base, out(&fx, "../escape.mp4", Format::Mp4, Quality::High));
    assert_eq!(run_job(&fx, JobRequest::Export(j)).unwrap_err().code, ErrorCode::PathInvalid);
}

#[test]
fn output_must_stay_in_the_chosen_folder() {
    let fx = Fixtures::new();
    let base = fx.basic("base.mp4", 1.0);
    let allowed = fx.path("chosen");
    std::fs::create_dir(&allowed).unwrap();
    let mut c = ctx(&fx);
    c.allowed_output_folder = Some(allowed.clone());
    let req = JobRequest::Export(export(&base, out(&fx, "elsewhere.mp4", Format::Mp4, Quality::High)));
    let e = framelark_core::execute(engine(), &req, &c, &CancelToken::new(), &|_p: Progress| {}, None).unwrap_err();
    assert_eq!(e.code, ErrorCode::PathNotAllowed);
    #[cfg(unix)]
    {
        // A symlinked folder inside the chosen one that points elsewhere.
        let outside = fx.path("outside");
        std::fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, allowed.join("link")).unwrap();
        let mut o = out(&fx, "x.mp4", Format::Mp4, Quality::High);
        o.path = allowed.join("link").join("x.mp4");
        let req = JobRequest::Export(export(&base, o));
        let e = framelark_core::execute(engine(), &req, &c, &CancelToken::new(), &|_p: Progress| {}, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::PathNotAllowed);
    }
}

#[cfg(unix)]
#[test]
fn read_only_output_folder() {
    if unsafe { libc_geteuid() } == 0 {
        // Root ignores file permissions, so the folder is never read-only.
        eprintln!("read_only_output_folder: running as root, permission check exercised via validate unit tests only");
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let fx = Fixtures::new();
    let base = fx.basic("base.mp4", 1.0);
    let ro = fx.path("ro");
    std::fs::create_dir(&ro).unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut o = out(&fx, "x.mp4", Format::Mp4, Quality::High);
    o.path = ro.join("x.mp4");
    let e = run_job(&fx, JobRequest::Export(export(&base, o))).unwrap_err();
    assert_eq!(e.code, ErrorCode::NoWritePermission);
}

#[cfg(unix)]
extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

#[test]
#[cfg_attr(windows, ignore = "Windows locks a file FFmpeg has open, so the source cannot be deleted mid-job")]
fn source_deleted_mid_job_leaves_no_output() {
    let fx = Fixtures::new();
    let src = fx.custom("long.mp4", "testsrc2=s=640x360:r=30:d=40", false, &["-c:v", "libx264", "-preset", "ultrafast"]);
    let victim = src.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        std::fs::remove_file(&victim).unwrap();
    });
    let mut j = export(&src, out(&fx, "o.mp4", Format::Mp4, Quality::High));
    j.output.encoder = Some("software".into());
    let r = run_job(&fx, JobRequest::Export(j));
    t.join().unwrap();
    assert!(r.is_err(), "job must fail when its source disappears");
    assert!(!fx.path("o.mp4").exists());
    assert!(no_partials(fx.dir.path()));
}

#[test]
fn source_never_modified_by_any_job() {
    let fx = Fixtures::new();
    let src = fx.basic("keep.mp4", 3.0);
    let before = file_md5(&src);
    let mtime = std::fs::metadata(&src).unwrap().modified().unwrap();
    let mut j = export(&src, out(&fx, "a.mp4", Format::Mp4, Quality::High));
    j.trim = Some(Range { start: 0.5, end: 2.0 });
    j.speed = Some(SpeedEdit { factor: 2.0, range: None, keep_pitch: true });
    run_job(&fx, JobRequest::Export(j)).unwrap();
    run_job(&fx, JobRequest::Split(SplitJob {
        source: src.clone(), mode: SplitMode::EqualParts { count: 2 }, fast_cut: true, output_folder: fx.dir.path().into(),
        base_name: "keep".into(), format: Format::Mp4, quality: Quality::Original, strip_metadata: true, overwrite_confirmed: false,
    })).unwrap();
    assert_eq!(file_md5(&src), before);
    assert_eq!(std::fs::metadata(&src).unwrap().modified().unwrap(), mtime);
}

#[test]
fn output_size_cap_stops_runaway_files() {
    let fx = Fixtures::new();
    let src = fx.basic("s.mp4", 2.0);
    // Ask for an absurd bitrate so the real file would pass a tiny cap.
    let mut j = export(&src, out(&fx, "huge.mp4", Format::Mp4, Quality::High));
    j.output.video_kbps = Some(200_000);
    j.output.encoder = Some("software".into());
    let planned = framelark_core::plan(engine(), &JobRequest::Export(j.clone()), &ctx(&fx)).unwrap();
    let args: Vec<String> = planned.plan.steps[0].args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let i = args.iter().position(|a| a == "-fs").expect("-fs present");
    assert!(args[i + 1].parse::<u64>().unwrap() >= 2 * 1024 * 1024 * 1024);
}

#[test]
fn every_ffmpeg_input_is_locked_to_local_files() {
    let fx = Fixtures::new();
    let src = fx.basic("s.mp4", 1.0);
    let img = fx.solid_png("o.png", "red", 8, 8);
    let mut j = export(&src, out(&fx, "o.mp4", Format::Mp4, Quality::High));
    j.overlays = vec![framelark_core::overlay::Overlay {
        id: "a".into(), kind: framelark_core::overlay::OverlayKind::Image, image: img, x: 0.5, y: 0.5, width: 0.1,
        rotation: 0.0, opacity: 1.0, start: 0.0, end: None, z: 0, text: None,
    }];
    let planned = framelark_core::plan(engine(), &JobRequest::Export(j), &ctx(&fx)).unwrap();
    let args: Vec<String> = planned.plan.steps[0].args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    for (i, a) in args.iter().enumerate() {
        if a == "-i" {
            assert!(args[i + 1].starts_with("file:"), "input not a file: URL: {}", args[i + 1]);
            assert!(args[..i].iter().rev().take(6).any(|x| x == "-protocol_whitelist"), "no protocol whitelist before input {i}");
        }
    }
    assert!(args.last().unwrap().starts_with("file:"));
}

#[test]
fn fuzzed_media_never_crashes_or_hangs() {
    let fx = Fixtures::new();
    let seeds = [fx.basic("seed.mp4", 1.0), fx.custom("seed.webm", "testsrc2=s=160x120:r=10:d=1", false, &["-c:v", "libvpx-vp9"]), fx.custom("seed.gif", "testsrc2=s=80x60:r=10:d=1", false, &[])];
    let mut rng: u64 = 0x9E3779B97F4A7C15;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let start = std::time::Instant::now();
    let mut cases = 0;
    for seed in &seeds {
        let bytes = std::fs::read(seed).unwrap();
        let ext = seed.extension().unwrap().to_str().unwrap();
        for k in 0..20 {
            let mut b = bytes.clone();
            let flips = 1 + (next() % 64) as usize;
            for _ in 0..flips {
                let at = (next() as usize) % b.len();
                b[at] = next() as u8;
            }
            if k % 5 == 0 {
                b.truncate((next() as usize) % b.len().max(1));
            }
            let p = fx.path(&format!("fuzz{cases}.{ext}"));
            std::fs::write(&p, &b).unwrap();
            cases += 1;
            // Either a clean error or a playable result; never a panic.
            if probe(engine(), &p).is_ok() {
                let j = export(&p, out(&fx, &format!("fuzz-out{cases}.mp4"), Format::Mp4, Quality::Small));
                let _ = run_job(&fx, JobRequest::Export(j));
            }
        }
    }
    assert_eq!(cases, 60);
    assert!(start.elapsed() < Duration::from_secs(240), "fuzz run too slow: {:?}", start.elapsed());
    assert!(no_partials(fx.dir.path()));
}

#[test]
fn crash_leftovers_cleaned_on_next_start() {
    let fx = Fixtures::new();
    let j = Journal::new(fx.path("journal.json"));
    let part = fx.path(".meme.mp4.abc.part");
    std::fs::write(&part, b"half").unwrap();
    j.add(std::slice::from_ref(&part));
    // ...app killed here, then started again:
    assert_eq!(Journal::new(fx.path("journal.json")).recover(), 1);
    assert!(!part.exists());
}

#[test]
#[cfg_attr(windows, ignore = "the hanging test double is a shell script")]
fn hung_child_is_stopped_by_watchdog() {
    use framelark_core::runner::*;
    let fx = Fixtures::new();
    let slow = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_upscaler/slow.sh");
    let plan = Plan {
        steps: vec![Step { program: slow, args: vec![], progress: ProgressSource::None, weight: 1.0, label: "x".into(), stall_secs: 1, cleanup_after: vec![], part: None }],
        outputs: vec![OutputFile::for_final(&fx.path("never.mp4"), "id")],
        temp_dir: None,
        timeout: Duration::from_secs(30),
        sources: vec![],
    };
    let t = std::time::Instant::now();
    let e = run(&plan, &CancelToken::new(), &|_p: Progress| {}, None).unwrap_err();
    assert_eq!(e.code, ErrorCode::Stalled);
    assert!(t.elapsed() < Duration::from_secs(5));
    let plan2 = Plan { timeout: Duration::from_secs(1), steps: vec![Step { stall_secs: 60, ..plan.steps[0].clone() }], ..plan };
    assert_eq!(run(&plan2, &CancelToken::new(), &|_p: Progress| {}, None).unwrap_err().code, ErrorCode::TimedOut);
}
