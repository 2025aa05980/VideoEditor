//! F7: overlays. One JSON description is shared by the preview (drawn on a
//! canvas over the player) and the export (composited by FFmpeg).
//!
//! Text is never handed to FFmpeg. The UI renders each caption to a
//! transparent PNG with the same code the preview uses, and the export
//! composites that PNG like any other image. That gives three things: the
//! export looks exactly like the preview, emoji and every script work (the
//! system text engine shapes them), and caption text cannot be interpreted
//! as an FFmpeg filter expression, because it never reaches FFmpeg.

use crate::engine::{image_kind, InputKind};
use crate::error::{AppError, ErrorCode, Result};
use crate::jobs::fmt_num;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_OVERLAYS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayKind {
    Text,
    Image,
    Sticker,
}

/// Text styling, stored so the caption can be re-rendered and edited. The
/// core does not draw text; it only checks these values are sane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    /// Font size as a fraction of frame height.
    pub size: f64,
    pub color: String,
    pub outline_color: String,
    /// Outline width as a fraction of font size.
    pub outline: f64,
    pub shadow: bool,
    #[serde(default = "center")]
    pub align: String,
    #[serde(default)]
    pub uppercase: bool,
}

fn center() -> String {
    "center".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    pub id: String,
    pub kind: OverlayKind,
    /// Picture to composite: the user's image, a bundled sticker, or the
    /// rendered caption PNG in the private temp folder.
    pub image: PathBuf,
    /// Centre of the overlay as a fraction of frame width/height. Values
    /// outside 0–1 put it partly or fully off-screen.
    pub x: f64,
    pub y: f64,
    /// Width as a fraction of frame width.
    pub width: f64,
    #[serde(default)]
    pub rotation: f64,
    #[serde(default = "one")]
    pub opacity: f64,
    /// Appear/disappear times in source seconds.
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: Option<f64>,
    /// Layer order; higher is on top.
    #[serde(default)]
    pub z: i32,
    #[serde(default)]
    pub text: Option<TextStyle>,
}

fn one() -> f64 {
    1.0
}

fn finite(v: f64) -> Result<f64> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(AppError::with(ErrorCode::OverlayInvalid, "number"))
    }
}

impl Overlay {
    pub fn validate(&self) -> Result<()> {
        let bad = |d: &str| Err(AppError::with(ErrorCode::OverlayInvalid, d.to_string()));
        finite(self.x)?;
        finite(self.y)?;
        finite(self.width)?;
        finite(self.rotation)?;
        finite(self.opacity)?;
        finite(self.start)?;
        if self.x.abs() > 10.0 || self.y.abs() > 10.0 {
            return bad("position");
        }
        if !(0.005..=4.0).contains(&self.width) {
            return bad("size");
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return bad("opacity");
        }
        if self.start < 0.0 {
            return bad("start");
        }
        if let Some(e) = self.end {
            finite(e)?;
            if e <= self.start {
                return bad("end");
            }
        }
        if self.id.len() > 64 {
            return bad("id");
        }
        crate::validate::validate_image(&self.image).map_err(|_| AppError::with(ErrorCode::OverlayInvalid, "image"))?;
        if let Some(t) = &self.text {
            if t.text.chars().count() > 2000 || !(t.size.is_finite() && t.size > 0.0 && t.size < 2.0) {
                return bad("text");
            }
        }
        Ok(())
    }

    pub fn input_kind(&self) -> InputKind {
        image_kind(&self.image)
    }
}

pub fn validate_all(list: &[Overlay]) -> Result<()> {
    if list.len() > MAX_OVERLAYS {
        return Err(AppError::with(ErrorCode::OverlayInvalid, "too many"));
    }
    for o in list {
        o.validate()?;
    }
    Ok(())
}

/// Build the filter-graph fragment that composites `overlays` onto
/// `base_label`. `first_input` is the FFmpeg input index of the first overlay
/// image (inputs are added in the order of the returned list). Frame size is
/// the displayed size of the video at this point in the graph. `time_offset`
/// is subtracted from overlay times (used when the input was trimmed with
/// `-ss`). `clip_secs` bounds animated GIF overlays.
///
/// Every value written into the graph is a number we formatted ourselves.
pub fn build_filter(
    overlays: &[Overlay],
    base_label: &str,
    first_input: usize,
    frame_w: u32,
    frame_h: u32,
    time_offset: f64,
    clip_secs: f64,
) -> (Vec<String>, String, Vec<Overlay>) {
    let mut sorted: Vec<Overlay> = overlays.to_vec();
    sorted.sort_by_key(|o| o.z);
    // Drop overlays that are never visible in the clip.
    sorted.retain(|o| o.end.map(|e| e - time_offset > 0.0).unwrap_or(true) && o.start - time_offset < clip_secs);
    let mut parts = Vec::new();
    let mut cur = base_label.to_string();
    for (i, o) in sorted.iter().enumerate() {
        let input = first_input + i;
        let ow = ((o.width * frame_w as f64).round() as i64).max(1);
        let rad = o.rotation.rem_euclid(360.0).to_radians();
        let a = (o.start - time_offset).max(0.0);
        let mut chain = format!("[{input}:v]");
        if o.input_kind() == InputKind::Gif {
            // Loop the animation for the clip length and start it when the
            // overlay appears.
            chain.push_str(&format!("trim=duration={},setpts=PTS-STARTPTS+{}/TB,", fmt_num(clip_secs), fmt_num(a)));
        }
        chain.push_str(&format!("format=rgba,scale={ow}:-1:flags=lanczos"));
        if o.opacity < 0.999 {
            chain.push_str(&format!(",colorchannelmixer=aa={}", fmt_num(o.opacity)));
        }
        if rad.abs() > 1e-6 {
            let r = fmt_num(rad);
            chain.push_str(&format!(",rotate=a={r}:c=none:ow='rotw({r})':oh='roth({r})'"));
        }
        let ol = format!("ol{i}");
        chain.push_str(&format!("[{ol}]"));
        parts.push(chain);
        let cx = fmt_num(o.x * frame_w as f64);
        let cy = fmt_num(o.y * frame_h as f64);
        let enable = match o.end {
            Some(e) => format!(":enable='between(t,{},{})'", fmt_num(a), fmt_num(e - time_offset)),
            None if a > 0.0 => format!(":enable='gte(t,{})'", fmt_num(a)),
            None => String::new(),
        };
        let out = format!("ov{i}");
        parts.push(format!("[{cur}][{ol}]overlay=x='{cx}-overlay_w/2':y='{cy}-overlay_h/2':eof_action=repeat:format=auto{enable}[{out}]"));
        cur = out;
    }
    (parts, cur, sorted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov(z: i32, start: f64, end: Option<f64>) -> Overlay {
        Overlay {
            id: format!("o{z}"),
            kind: OverlayKind::Image,
            image: PathBuf::from("/tmp/x.png"),
            x: 0.5,
            y: 0.25,
            width: 0.5,
            rotation: 0.0,
            opacity: 1.0,
            start,
            end,
            z,
            text: None,
        }
    }

    #[test]
    fn layers_sorted_and_timed() {
        let list = vec![ov(2, 1.0, Some(3.0)), ov(1, 0.0, None)];
        let (parts, out, sorted) = build_filter(&list, "v0", 1, 640, 360, 0.0, 10.0);
        assert_eq!(sorted[0].z, 1);
        assert_eq!(out, "ov1");
        assert!(parts[1].contains("x='320-overlay_w/2'"));
        assert!(parts[1].contains("y='90-overlay_h/2'"));
        assert!(!parts[1].contains("enable"));
        assert!(parts[3].contains("enable='between(t,1,3)'"));
    }

    #[test]
    fn trimmed_offset_shifts_and_drops() {
        let list = vec![ov(0, 0.0, Some(1.0)), ov(1, 5.0, Some(7.0))];
        let (_, _, sorted) = build_filter(&list, "v", 1, 100, 100, 2.0, 4.0);
        assert_eq!(sorted.len(), 1);
        let (parts, _, _) = build_filter(&list[1..], "v", 1, 100, 100, 2.0, 4.0);
        assert!(parts[1].contains("between(t,3,5)"));
    }

    #[test]
    fn opacity_and_rotation() {
        let mut o = ov(0, 0.0, None);
        o.opacity = 0.5;
        o.rotation = 90.0;
        let (parts, _, _) = build_filter(&[o], "v", 1, 100, 100, 0.0, 4.0);
        assert!(parts[0].contains("colorchannelmixer=aa=0.5"));
        assert!(parts[0].contains("rotate=a=1.570796"));
    }

    #[test]
    fn rejects_bad_values() {
        let mut o = ov(0, 0.0, None);
        o.opacity = 2.0;
        assert!(o.validate().is_err());
        let mut o = ov(0, 0.0, None);
        o.x = f64::NAN;
        assert!(o.validate().is_err());
        let mut o = ov(0, 2.0, Some(1.0));
        o.image = PathBuf::from("/nonexistent.png");
        assert!(o.validate().is_err());
    }
}
