//! M1: F1 open and inspect, F2 convert, F9 export.
mod common;
use common::*;
use framelark_core::error::ErrorCode;
use framelark_core::jobs::*;
use framelark_core::probe::probe;

#[test]
fn f1_probe_basic_clip() {
    let fx = Fixtures::new();
    let src = fx.basic("clip one.mp4", 2.0);
    let m = probe(engine(), &src).unwrap();
    let v = m.video.as_ref().unwrap();
    assert_eq!((v.width, v.height), (320, 240));
    assert!((v.fps - 30.0).abs() < 0.01);
    assert_eq!(v.codec, "h264");
    assert!((m.duration - 2.0).abs() < 0.1);
    assert_eq!(m.audio.len(), 1);
    assert_eq!(m.audio[0].codec, "aac");
}

#[test]
fn f1_probe_rotated_phone_video() {
    let fx = Fixtures::new();
    let src = fx.basic("a.mp4", 1.0);
    let rot = fx.path("rotated.mp4");
    ffmpeg(&["-display_rotation", "90", "-i", src.to_str().unwrap(), "-c", "copy", rot.to_str().unwrap()]);
    let m = probe(engine(), &rot).unwrap();
    let v = m.video.unwrap();
    assert_eq!((v.width, v.height), (240, 320), "display size is rotated");
    assert!(m.notes.contains(&"rotated".into()));
    // Re-encoding applies the rotation to the pixels.
    let r = run_job(&fx, JobRequest::Export(export(&rot, out(&fx, "rot-out.mp4", Format::Mp4, Quality::High)))).unwrap();
    assert_eq!(video_size(&r.outputs[0]), (240, 320));
}

#[test]
fn f1_probe_no_audio_gif_and_odd_names() {
    let fx = Fixtures::new();
    let silent = fx.custom("silent ünïcødé 名前 ; rm -rf ~ $(x).mp4", "testsrc2=s=160x120:r=25:d=1", false, &["-c:v", "libx264"]);
    let m = probe(engine(), &silent).unwrap();
    assert!(m.notes.contains(&"no_audio".into()));
    let gif = fx.custom("-i.gif", "testsrc2=s=100x80:r=10:d=1", false, &[]);
    let m = probe(engine(), &gif).unwrap();
    assert_eq!(m.video.unwrap().codec, "gif");
    for (name, args) in [("x.mkv", vec!["-c:v", "libx264"]), ("x.webm", vec!["-c:v", "libvpx-vp9"]), ("x.avi", vec!["-c:v", "mpeg4"]), ("x.mov", vec!["-c:v", "libx264"]), ("x.m4v", vec!["-c:v", "libx264"])] {
        let p = fx.custom(name, "testsrc2=s=160x120:r=25:d=1", false, &args);
        assert!(probe(engine(), &p).is_ok(), "{name}");
    }
}

#[test]
fn f1_bad_files_give_clear_errors() {
    let fx = Fixtures::new();
    let empty = fx.path("empty.mp4");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(probe(engine(), &empty).unwrap_err().code, ErrorCode::FileEmpty);
    let junk = fx.path("junk.mp4");
    std::fs::write(&junk, vec![0x5Au8; 50_000]).unwrap();
    assert!(matches!(probe(engine(), &junk).unwrap_err().code, ErrorCode::FileCorrupt | ErrorCode::UnsupportedFormat));
    let src = fx.basic("t.mp4", 2.0);
    let bytes = std::fs::read(&src).unwrap();
    let trunc = fx.path("truncated.mp4");
    std::fs::write(&trunc, &bytes[..bytes.len() / 3]).unwrap();
    assert!(probe(engine(), &trunc).is_err());
    // A text playlist renamed to .mp4 must not be parsed as a playlist.
    let pl = fx.path("playlist.mp4");
    std::fs::write(&pl, format!("#EXTM3U\n#EXTINF:1,\n{}\n", src.display())).unwrap();
    assert!(probe(engine(), &pl).is_err());
    assert_eq!(probe(engine(), &fx.path("missing.mp4")).unwrap_err().code, ErrorCode::FileNotFound);
}

#[test]
fn f2_keep_quality_copies_bit_identical_video() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 2.0);
    let before = file_md5(&src);
    for (name, f) in [("copy.mkv", Format::Mkv), ("copy.mov", Format::Mov), ("copy.mp4", Format::Mp4)] {
        let r = run_job(&fx, JobRequest::Export(export(&src, out(&fx, name, f, Quality::Original)))).unwrap();
        assert_eq!(r.estimate.quality, QualityStatement::NoReencode);
        assert_eq!(video_stream_md5(&r.outputs[0]), video_stream_md5(&src), "{name} video must be bit-identical");
    }
    assert_eq!(file_md5(&src), before, "source untouched");
}

#[test]
fn f2_reencode_when_container_cannot_hold_codec() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 2.0);
    let r = run_job(&fx, JobRequest::Export(export(&src, out(&fx, "o.webm", Format::Webm, Quality::Original)))).unwrap();
    assert_eq!(r.estimate.quality, QualityStatement::HighQuality, "must say it re-encoded");
    let j = ffprobe_json(&r.outputs[0]);
    let codecs: Vec<&str> = j["streams"].as_array().unwrap().iter().map(|s| s["codec_name"].as_str().unwrap()).collect();
    assert!(codecs.contains(&"vp9") && codecs.contains(&"opus"), "{codecs:?}");
    assert!(ssim(&r.outputs[0], &src) > 0.95);
}

#[test]
fn f2_high_quality_reencode_meets_ssim() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 2.0);
    let mut o = out(&fx, "hq.mp4", Format::Mp4, Quality::High);
    o.encoder = Some("software".into());
    let r = run_job(&fx, JobRequest::Export(ExportJob { overlays: vec![], ..export(&src, o) })).unwrap();
    // A plain High export of an H.264 file into MP4 re-encodes.
    assert_eq!(r.estimate.quality, QualityStatement::HighQuality);
    let s = ssim(&r.outputs[0], &src);
    assert!(s >= 0.98, "ssim {s}");
    let small = run_job(&fx, JobRequest::Export(export(&src, out(&fx, "small.mp4", Format::Mp4, Quality::Small)))).unwrap();
    assert_eq!(small.estimate.quality, QualityStatement::Smaller);
}

#[test]
fn f2_gif_and_audio_only_and_video_only() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 2.0);
    let r = run_job(&fx, JobRequest::Export(export(&src, out(&fx, "meme.gif", Format::Gif, Quality::High)))).unwrap();
    let j = ffprobe_json(&r.outputs[0]);
    assert_eq!(j["streams"][0]["codec_name"], "gif");
    assert!(r.estimate.warnings.contains(&"gif_colors".into()));
    // Video only -> mp4 has no audio track.
    let silent = fx.custom("silent.mp4", "testsrc2=s=160x120:r=25:d=1", false, &["-c:v", "libx264"]);
    let r = run_job(&fx, JobRequest::Export(export(&silent, out(&fx, "silent.webm", Format::Webm, Quality::High)))).unwrap();
    assert!(!has_audio(&r.outputs[0]));
    // Audio only (an .m4v with no picture) converts audio.
    let audio_only = fx.path("voice.m4v");
    ffmpeg(&["-f", "lavfi", "-i", "sine=d=1", "-c:a", "aac", "-f", "mp4", audio_only.to_str().unwrap()]);
    let r = run_job(&fx, JobRequest::Export(export(&audio_only, out(&fx, "voice.mkv", Format::Mkv, Quality::High)))).unwrap();
    assert!(has_audio(&r.outputs[0]));
    let gif_from_audio = run_job(&fx, JobRequest::Export(export(&audio_only, out(&fx, "x.gif", Format::Gif, Quality::High))));
    assert_eq!(gif_from_audio.unwrap_err().code, ErrorCode::NoVideoStream);
}

#[test]
fn f9_metadata_stripped_by_default() {
    let fx = Fixtures::new();
    let src = fx.path("phone.mov");
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=s=160x120:r=25:d=1", "-c:v", "libx264",
        "-metadata", "location=+40.7128-074.0060/", "-metadata", "make=TestPhone", "-metadata", "model=X1",
        src.to_str().unwrap(),
    ]);
    let tags = |p: &std::path::Path| ffprobe_json(p)["format"]["tags"].clone();
    assert!(tags(&src).to_string().contains("TestPhone"));
    for q in [Quality::Original, Quality::High] {
        let r = run_job(&fx, JobRequest::Export(export(&src, out(&fx, &format!("clean-{q:?}.mov"), Format::Mov, q)))).unwrap();
        let t = tags(&r.outputs[0]).to_string();
        assert!(!t.contains("TestPhone") && !t.contains("40.7128"), "{q:?}: {t}");
    }
    let mut keep = out(&fx, "keep.mov", Format::Mov, Quality::Original);
    keep.strip_metadata = false;
    let r = run_job(&fx, JobRequest::Export(export(&src, keep))).unwrap();
    assert!(tags(&r.outputs[0]).to_string().contains("TestPhone"));
}

#[test]
fn f9_output_rules() {
    let fx = Fixtures::new();
    let src = fx.basic("src.mp4", 1.0);
    // Cannot write over the source, even when "overwrite" is confirmed.
    let mut o = out(&fx, "src.mp4", Format::Mp4, Quality::High);
    o.overwrite_confirmed = true;
    assert_eq!(run_job(&fx, JobRequest::Export(export(&src, o))).unwrap_err().code, ErrorCode::OutputSameAsSource);
    // Existing file needs confirmation.
    let existing = fx.path("taken.mp4");
    std::fs::write(&existing, b"keep me").unwrap();
    let e = run_job(&fx, JobRequest::Export(export(&src, out(&fx, "taken.mp4", Format::Mp4, Quality::High)))).unwrap_err();
    assert_eq!(e.code, ErrorCode::OutputExists);
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
    let mut o = out(&fx, "taken.mp4", Format::Mp4, Quality::High);
    o.overwrite_confirmed = true;
    assert!(run_job(&fx, JobRequest::Export(export(&src, o))).is_ok());
    // Resolution option and size estimate.
    let big = fx.custom("big.mp4", "testsrc2=s=1280x720:r=30:d=1", true, &["-c:v", "libx264", "-c:a", "aac"]);
    let mut o = out(&fx, "720to360.mp4", Format::Mp4, Quality::High);
    o.max_short_side = Some(360);
    let r = run_job(&fx, JobRequest::Export(export(&big, o))).unwrap();
    assert_eq!(video_size(&r.outputs[0]), (640, 360));
    assert!(r.estimate.estimated_bytes > 0);
    assert!(no_partials(fx.dir.path()));
}

#[test]
fn f9_frame_rate_and_aspect_preserved() {
    let fx = Fixtures::new();
    let src = fx.custom("ntsc.mp4", "testsrc2=s=426x240:r=30000/1001:d=2", true, &["-c:v", "libx264", "-c:a", "aac"]);
    let r = run_job(&fx, JobRequest::Export(export(&src, out(&fx, "o.mp4", Format::Mp4, Quality::High)))).unwrap();
    let j = ffprobe_json(&r.outputs[0]);
    let v = j["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(v["avg_frame_rate"], "30000/1001");
    assert_eq!((v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap()), (426, 240));
}
