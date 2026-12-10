// Overlays: one description shared by the preview and the export.
//
// Captions are drawn by `renderCaption` into a bitmap. The preview draws that
// bitmap over the video; the export saves the very same bitmap (at the
// video's full size) as a PNG and FFmpeg composites it. So what you see is
// what you get, emoji and all scripts work, and caption text never reaches
// FFmpeg as text.
import type { Overlay, TextStyle } from "./types";

export const FONTS: { id: string; label: string; family: string; weight: number }[] = [
  { id: "anton", label: "Meme (Impact-style)", family: "Anton", weight: 400 },
  { id: "bangers", label: "Comic", family: "Bangers", weight: 400 },
  { id: "comic-neue", label: "Handwritten", family: "Comic Neue", weight: 700 },
  { id: "noto-sans", label: "Clean", family: "Noto Sans", weight: 700 },
];

const FALLBACK = `"Noto Sans", system-ui, "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", sans-serif`;

/** CSS font shorthand without the size, e.g. `700 "Noto Sans", …`. */
export function fontFamily(id: string): string {
  const f = FONTS.find((x) => x.id === id) ?? FONTS[0];
  return `"${f.family}", ${FALLBACK}`;
}

function fontWeight(id: string): number {
  return (FONTS.find((x) => x.id === id) ?? FONTS[0]).weight;
}

export function memeStyle(text: string): TextStyle {
  return { text, font: "anton", size: 0.1, color: "#FFFFFF", outline_color: "#000000", outline: 0.08, shadow: false, align: "center", uppercase: true };
}

let idN = 0;
export function newId(prefix = "o"): string {
  idN += 1;
  return `${prefix}${Date.now().toString(36)}${idN}`;
}

/** Top and bottom meme captions. */
export function memePreset(top: string, bottom: string, z0: number): Overlay[] {
  const mk = (text: string, y: number, z: number): Overlay => ({
    id: newId("t"), kind: "text", image: "", x: 0.5, y, width: 0.5, rotation: 0, opacity: 1, start: 0, end: null, z, text: memeStyle(text),
  });
  return [mk(top, 0.1, z0), mk(bottom, 0.9, z0 + 1)];
}

export interface TextMeasure {
  measure(text: string): number;
}

/**
 * Lay out caption text: wrap to `maxWidth`, and shrink the font when a word
 * is too long or the block is too tall. Pure, so it is unit-tested.
 */
export function layoutText(text: string, fontPx: number, maxWidth: number, maxHeight: number, measureAt: (px: number) => TextMeasure, minPx = 8): { lines: string[]; fontPx: number; lineHeight: number } {
  let px = fontPx;
  const paragraphs = text.replace(/\r/g, "").split("\n");
  for (;;) {
    const m = measureAt(px);
    const lines: string[] = [];
    let fits = true;
    for (const para of paragraphs) {
      const words = para.split(/\s+/).filter(Boolean);
      if (words.length === 0) {
        lines.push("");
        continue;
      }
      let cur = "";
      for (const w of words) {
        const trial = cur ? `${cur} ${w}` : w;
        if (m.measure(trial) <= maxWidth) {
          cur = trial;
        } else {
          if (cur) lines.push(cur);
          cur = w;
          if (m.measure(w) > maxWidth) fits = false;
        }
      }
      lines.push(cur);
    }
    const lineHeight = px * 1.15;
    if ((fits && lines.length * lineHeight <= maxHeight) || px <= minPx) {
      return { lines, fontPx: px, lineHeight };
    }
    px = Math.max(minPx, Math.floor(px * 0.9));
  }
}

export interface Rendered {
  canvas: HTMLCanvasElement;
  /** Width as a fraction of the frame width (what Overlay.width means). */
  widthFrac: number;
}

/** Draw a caption for a frame of `frameW` x `frameH` pixels. */
export function renderCaption(style: TextStyle, frameW: number, frameH: number): Rendered {
  const text = style.uppercase ? style.text.toUpperCase() : style.text;
  const family = fontFamily(style.font);
  const weight = fontWeight(style.font);
  const scratch = document.createElement("canvas").getContext("2d")!;
  const measureAt = (px: number): TextMeasure => {
    scratch.font = `${weight} ${px}px ${family}`;
    return { measure: (s: string) => scratch.measureText(s).width };
  };
  const basePx = Math.max(6, Math.round(style.size * frameH));
  const { lines, fontPx, lineHeight } = layoutText(text || " ", basePx, frameW * 0.92, frameH * 0.6, measureAt);
  const stroke = style.outline > 0 ? Math.max(1, style.outline * fontPx) : 0;
  const pad = Math.ceil(stroke + (style.shadow ? fontPx * 0.12 : 0) + fontPx * 0.08);
  const m = measureAt(fontPx);
  const textW = Math.max(1, ...lines.map((l) => m.measure(l)));
  const w = Math.ceil(textW + pad * 2);
  const h = Math.ceil(lines.length * lineHeight + pad * 2);
  const c = document.createElement("canvas");
  c.width = Math.max(1, w);
  c.height = Math.max(1, h);
  const ctx = c.getContext("2d");
  if (!ctx) return { canvas: c, widthFrac: c.width / frameW };
  ctx.font = `${weight} ${fontPx}px ${family}`;
  ctx.textBaseline = "middle";
  const align = style.align === "left" ? "left" : style.align === "right" ? "right" : "center";
  ctx.textAlign = align;
  const x = align === "left" ? pad : align === "right" ? w - pad : w / 2;
  lines.forEach((line, i) => {
    const y = pad + lineHeight * (i + 0.5);
    if (style.shadow) {
      ctx.save();
      ctx.shadowColor = "rgba(0,0,0,0.75)";
      ctx.shadowBlur = fontPx * 0.12;
      ctx.shadowOffsetX = fontPx * 0.05;
      ctx.shadowOffsetY = fontPx * 0.05;
      ctx.fillStyle = style.color;
      ctx.fillText(line, x, y);
      ctx.restore();
    }
    if (stroke > 0) {
      ctx.lineJoin = "round";
      ctx.miterLimit = 2;
      ctx.lineWidth = stroke * 2;
      ctx.strokeStyle = style.outline_color;
      ctx.strokeText(line, x, y);
    }
    ctx.fillStyle = style.color;
    ctx.fillText(line, x, y);
  });
  return { canvas: c, widthFrac: c.width / frameW };
}

export function styleKey(s: TextStyle, w: number, h: number): string {
  return JSON.stringify([s, w, h]);
}

export function isVisible(o: Overlay, t: number): boolean {
  return t >= o.start && (o.end === null || t < o.end);
}

/** Draw overlays on a preview canvas sized `cw` x `ch`. `bitmap` returns the
 * picture for an overlay (rendered caption or loaded image). */
export function drawOverlays(
  ctx: CanvasRenderingContext2D,
  overlays: Overlay[],
  t: number,
  cw: number,
  ch: number,
  bitmap: (o: Overlay) => CanvasImageSource | null,
  aspect: (o: Overlay) => number,
  selectedId: string | null,
) {
  ctx.clearRect(0, 0, cw, ch);
  const sorted = [...overlays].sort((a, b) => a.z - b.z);
  for (const o of sorted) {
    if (!isVisible(o, t)) continue;
    const img = bitmap(o);
    const w = o.width * cw;
    const h = w * aspect(o);
    ctx.save();
    ctx.globalAlpha = o.opacity;
    ctx.translate(o.x * cw, o.y * ch);
    ctx.rotate((o.rotation * Math.PI) / 180);
    if (img) ctx.drawImage(img, -w / 2, -h / 2, w, h);
    if (o.id === selectedId) {
      ctx.globalAlpha = 1;
      ctx.strokeStyle = "#FFC93C";
      ctx.lineWidth = 2;
      ctx.setLineDash([6, 4]);
      ctx.strokeRect(-w / 2 - 3, -h / 2 - 3, w + 6, h + 6);
    }
    ctx.restore();
  }
}

/** Topmost visible overlay under a point (in canvas pixels). */
export function hitTest(overlays: Overlay[], t: number, px: number, py: number, cw: number, ch: number, aspect: (o: Overlay) => number): Overlay | null {
  const sorted = [...overlays].sort((a, b) => b.z - a.z);
  for (const o of sorted) {
    if (!isVisible(o, t)) continue;
    const w = o.width * cw;
    const h = w * aspect(o);
    // Rotate the point into the overlay's frame.
    const dx = px - o.x * cw;
    const dy = py - o.y * ch;
    const a = (-o.rotation * Math.PI) / 180;
    const rx = dx * Math.cos(a) - dy * Math.sin(a);
    const ry = dx * Math.sin(a) + dy * Math.cos(a);
    if (Math.abs(rx) <= w / 2 && Math.abs(ry) <= h / 2) return o;
  }
  return null;
}

export function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

export async function ensureFonts(): Promise<void> {
  if (typeof document === "undefined" || !document.fonts) return;
  await Promise.all(FONTS.map((f) => document.fonts.load(`${f.weight} 32px "${f.family}"`).catch(() => undefined)));
}

export async function canvasToPng(c: HTMLCanvasElement): Promise<Uint8Array> {
  const blob: Blob = await new Promise((res, rej) => c.toBlob((b) => (b ? res(b) : rej(new Error("png"))), "image/png"));
  return new Uint8Array(await blob.arrayBuffer());
}
