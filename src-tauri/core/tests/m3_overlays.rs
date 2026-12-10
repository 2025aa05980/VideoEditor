//! M3: F7 overlays. Pixel tests render a frame at a known time and check the
//! overlay area.
mod common;
use common::*;
use framelark_core::jobs::*;
use framelark_core::overlay::{Overlay, OverlayKind};
use std::path::{Path, PathBuf};

const BLUE: [u8; 3] = [0, 0, 255];
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];

fn blue_clip(fx: &Fixtures) -> PathBuf {
    fx.custom("blue.mp4", "color=c=blue:s=320x240:r=30:d=4", true, &["-c:v", "libx264", "-crf", "10", "-c:a", "aac"])
}

#[allow(clippy::too_many_arguments)]
fn ov(id: &str, image: &Path, x: f64, y: f64, w: f64, start: f64, end: Option<f64>, z: i32) -> Overlay {
    Overlay { id: id.into(), kind: OverlayKind::Image, image: image.to_path_buf(), x, y, width: w, rotation: 0.0, opacity: 1.0, start, end, z, text: None }
}

fn render(fx: &Fixtures, src: &Path, name: &str, overlays: Vec<Overlay>, edit: impl FnOnce(&mut ExportJob)) -> PathBuf {
    let mut j = export(src, out(fx, name, Format::Mp4, Quality::High));
    j.overlays = overlays;
    edit(&mut j);
    let r = run_job(fx, JobRequest::Export(j)).unwrap();
    assert_eq!(r.estimate.quality, QualityStatement::HighQuality, "overlays always re-encode");
    r.outputs[0].clone()
}

#[test]
fn overlay_appears_where_and_when_set() {
    let fx = Fixtures::new();
    let src = blue_clip(&fx);
    let red = fx.solid_png("red.png", "red", 64, 64);
    // Centre at (0.5, 0.5), 20% of width = 64 px, visible 1 s–2 s.
    let o = render(&fx, &src, "o.mp4", vec![ov("r", &red, 0.5, 0.5, 0.2, 1.0, Some(2.0), 0)], |_| {});
    assert!(close(pixel(&o, 1.5, 160, 120), RED, 40), "centre is red while visible");
    assert!(close(pixel(&o, 1.5, 10, 10), BLUE, 40), "corner stays blue");
    assert!(close(pixel(&o, 0.5, 160, 120), BLUE, 40), "not visible before start");
    assert!(close(pixel(&o, 3.0, 160, 120), BLUE, 40), "not visible after end");
    // Edges: 64 px wide centred on 160 -> 128..192.
    assert!(close(pixel(&o, 1.5, 131, 120), RED, 60));
    assert!(close(pixel(&o, 1.5, 124, 120), BLUE, 60));
}

#[test]
fn layer_order_transparency_and_opacity() {
    let fx = Fixtures::new();
    let src = blue_clip(&fx);
    let red = fx.solid_png("red.png", "red", 32, 32);
    let green = fx.solid_png("green.png", "lime", 32, 32);
    let o = render(&fx, &src, "layers.mp4", vec![ov("g", &green, 0.5, 0.5, 0.2, 0.0, None, 2), ov("r", &red, 0.5, 0.5, 0.2, 0.0, None, 1)], |_| {});
    assert!(close(pixel(&o, 1.0, 160, 120), GREEN, 50), "higher z on top");

    // Fully transparent PNG changes nothing; half opacity blends.
    let clear = fx.path("clear.png");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red@0.0:s=32x32,format=rgba", "-frames:v", "1", "-update", "1", clear.to_str().unwrap()]);
    let mut half = ov("h", &red, 0.25, 0.5, 0.2, 0.0, None, 0);
    half.opacity = 0.5;
    let o = render(&fx, &src, "alpha.mp4", vec![ov("c", &clear, 0.75, 0.5, 0.2, 0.0, None, 0), half], |_| {});
    assert!(close(pixel(&o, 1.0, 240, 120), BLUE, 40), "transparent image is invisible");
    let p = pixel(&o, 1.0, 80, 120);
    assert!(p[0] > 90 && p[0] < 170 && p[2] > 90 && p[2] < 170, "half opacity blends: {p:?}");
}

#[test]
fn rotation_offscreen_and_many_overlays() {
    let fx = Fixtures::new();
    let src = blue_clip(&fx);
    let bar = fx.solid_png("bar.png", "red", 100, 10);
    let mut rot = ov("rot", &bar, 0.5, 0.5, 0.3, 0.0, None, 0);
    rot.rotation = 90.0;
    let off = ov("off", &bar, 1.05, -0.02, 0.3, 0.0, None, 1);
    let mut list = vec![rot, off];
    for i in 0..12 {
        list.push(ov(&format!("m{i}"), &bar, 0.1 + i as f64 * 0.07, 0.9, 0.05, 0.0, Some(3.0), 2 + i));
    }
    let o = render(&fx, &src, "rot.mp4", list, |_| {});
    // Rotated 90°: now tall and thin through the centre.
    assert!(close(pixel(&o, 1.0, 160, 90), RED, 60), "rotated bar covers above centre");
    assert!(close(pixel(&o, 1.0, 120, 120), BLUE, 60), "rotated bar no longer wide");
}

#[test]
fn overlays_follow_trim_and_speed() {
    let fx = Fixtures::new();
    let src = blue_clip(&fx);
    let red = fx.solid_png("red.png", "red", 32, 32);
    // Visible 2 s–3 s of the source. Trim from 1 s, then 2x speed:
    // output time = (source - 1) / 2 -> visible 0.5 s–1.0 s.
    let o = render(&fx, &src, "ts.mp4", vec![ov("r", &red, 0.5, 0.5, 0.2, 2.0, Some(3.0), 0)], |j| {
        j.trim = Some(Range { start: 1.0, end: 4.0 });
        j.speed = Some(SpeedEdit { factor: 2.0, range: None, keep_pitch: true });
    });
    assert!(close(pixel(&o, 0.75, 160, 120), RED, 40));
    assert!(close(pixel(&o, 0.25, 160, 120), BLUE, 40));
    assert!(close(pixel(&o, 1.25, 160, 120), BLUE, 40));
}

#[test]
fn animated_gif_overlay_and_jpeg() {
    let fx = Fixtures::new();
    let src = blue_clip(&fx);
    let gif = fx.path("sticker.gif");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:s=40x40:r=5:d=0.4,format=rgb24", gif.to_str().unwrap()]);
    let jpg = fx.path("photo.jpg");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=lime:s=40x40:d=1", "-frames:v", "1", "-update", "1", jpg.to_str().unwrap()]);
    let mut sticker = ov("s", &gif, 0.3, 0.5, 0.15, 0.0, None, 0);
    sticker.kind = OverlayKind::Sticker;
    let o = render(&fx, &src, "gif.mp4", vec![sticker, ov("j", &jpg, 0.7, 0.5, 0.15, 0.0, None, 1)], |_| {});
    // A 0.4 s GIF loops for the whole clip.
    assert!(close(pixel(&o, 3.5, 96, 120), RED, 60), "gif still showing (looped)");
    assert!(close(pixel(&o, 3.5, 224, 120), GREEN, 60));
    let d = stream_duration(&o, "video");
    assert!((d - 4.0).abs() < 0.1, "looping sticker does not extend the clip: {d}");
}

#[test]
fn caption_png_with_emoji_and_long_text_is_just_an_image() {
    // Captions arrive as PNGs rendered by the UI. A file whose *name* holds
    // filter syntax is still only a file.
    let fx = Fixtures::new();
    let src = blue_clip(&fx);
    // Windows does not allow ':' in file names; keep the rest of the filter-like name.
    let name = if cfg!(windows) { "caption [0 v]scale=1;drawtext=text='x' 😀.png" } else { "caption [0:v]scale=1:1;drawtext=text='x' 😀.png" };
    let cap = fx.solid_png(name, "white", 200, 40);
    let o = render(&fx, &src, "cap.mp4", vec![ov("c", &cap, 0.5, 0.15, 0.9, 0.0, None, 0)], |_| {});
    assert!(close(pixel(&o, 1.0, 160, 36), [255, 255, 255], 40));
    assert_eq!(video_size(&o), (320, 240));
}
