import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import en from "../i18n/en.json";
import { formatBytes, formatTime, hasKey, t } from "../i18n";
import { reducer, LIMIT, type History } from "../lib/history";
import { hitTest, isVisible, layoutText, memePreset } from "../lib/overlay";
import { initialEdit, outputLength, speedEdit } from "../screens/Editor";
import { equalCuts } from "../screens/Split";
import { moveItem } from "../screens/Merge";
import { sampleInfo } from "../lib/mock";
import type { Overlay } from "../lib/types";

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return f === "test" ? [] : sources(p);
    return /\.(ts|tsx)$/.test(f) ? [p] : [];
  });
}

describe("translation file", () => {
  const src = sources(join(__dirname, "..")).map((f) => readFileSync(f, "utf8")).join("\n");
  it("has every literal key used in the code", () => {
    const keys = [...src.matchAll(/\bt\(\s*"([a-zA-Z0-9_.]+)"/g)].map((m) => m[1]);
    expect(keys.length).toBeGreaterThan(100);
    const missing = keys.filter((k) => !hasKey(k));
    expect(missing).toEqual([]);
  });
  it("has every key built from a template prefix", () => {
    const families: Record<string, string[]> = {
      "error.": ["file_not_found", "file_empty", "file_corrupt", "unsupported_format", "unsupported_codec", "no_video_stream", "path_invalid", "path_not_allowed", "output_same_as_source", "output_exists", "output_folder_missing", "no_write_permission", "disk_full", "not_enough_disk_space", "not_enough_memory", "speed_out_of_range", "speed_bad_step", "range_invalid", "zero_length_part", "too_few_clips", "upscale_target_not_larger", "upscale_unavailable", "overlay_invalid", "cancelled", "timed_out", "stalled", "output_too_large", "engine_missing", "no_encoder", "engine_failed", "source_changed", "project_invalid", "internal"],
      "export.statement.": ["no_reencode", "high_quality", "smaller"],
      "warning.": ["fast_cut_keyframe", "fast_cut_unavailable", "gif_large", "gif_colors", "vfr_made_constant", "hdr_to_sdr", "very_large_upscale", "ai_unavailable_fast_used", "ai_partial_then_smooth", "mixed_aspect_letterbox", "mixed_aspect_crop"],
      "job.step.": ["encoding", "copying", "splitting", "joining", "matching", "reading_frames", "upscaling"],
      "info.note.": ["variable_frame_rate", "rotated", "no_audio", "large_file", "hdr"],
    };
    for (const [prefix, names] of Object.entries(families)) for (const n of names) expect(hasKey(prefix + n), prefix + n).toBe(true);
  });
  it("matches every error code the Rust core can return", () => {
    const rust = readFileSync(join(__dirname, "../../../src-tauri/core/src/error.rs"), "utf8");
    const body = rust.slice(rust.indexOf("pub enum ErrorCode"), rust.indexOf("}", rust.indexOf("pub enum ErrorCode")));
    const codes = [...body.matchAll(/^\s+([A-Z][A-Za-z]+),/gm)].map((m) => m[1].replace(/[A-Z]/g, (c, i) => (i ? "_" : "") + c.toLowerCase()));
    expect(codes.length).toBeGreaterThan(25);
    for (const c of codes) expect(hasKey(`error.${c}`), c).toBe(true);
  });
  it("fills parameters and has no empty strings", () => {
    expect(t("speed.label", { x: "1.5" })).toBe("Speed: 1.5x");
    for (const [k, v] of Object.entries(en)) expect(v.trim().length, k).toBeGreaterThan(0);
  });
  it("formats numbers and times", () => {
    expect(formatTime(83.5, true)).toBe("1:23.5");
    expect(formatTime(3725)).toBe("1:02:05");
    expect(formatBytes(4_200_000)).toMatch(/4[.,]2 MB/);
  });
});

describe("undo history", () => {
  type H = History<number> & { pending?: number };
  const start: H = { past: [], present: 0, future: [] };
  it("undoes and redoes", () => {
    let h = reducer(start, { type: "set", value: 1, commit: true });
    h = reducer(h, { type: "set", value: 2, commit: true });
    h = reducer(h, { type: "undo" });
    expect(h.present).toBe(1);
    h = reducer(h, { type: "redo" });
    expect(h.present).toBe(2);
    h = reducer(h, { type: "undo" });
    h = reducer(h, { type: "set", value: 5, commit: true });
    expect(h.future).toEqual([]);
  });
  it("records a drag as one step", () => {
    let h = reducer(start, { type: "set", value: 1, commit: false });
    h = reducer(h, { type: "set", value: 2, commit: false });
    h = reducer(h, { type: "set", value: 3, commit: false });
    h = reducer(h, { type: "commit" });
    expect(h.past).toEqual([0]);
    h = reducer(h, { type: "undo" });
    expect(h.present).toBe(0);
  });
  it("is bounded", () => {
    let h: H = start;
    for (let i = 1; i < LIMIT + 50; i++) h = reducer(h, { type: "set", value: i, commit: true });
    expect(h.past.length).toBe(LIMIT);
  });
});

describe("caption layout", () => {
  const mono = (px: number) => ({ measure: (s: string) => s.length * px * 0.6 });
  it("wraps long text", () => {
    const r = layoutText("when the code works on the first try", 40, 400, 1000, mono);
    expect(r.lines.length).toBeGreaterThan(1);
    for (const l of r.lines) expect(mono(r.fontPx).measure(l)).toBeLessThanOrEqual(400);
  });
  it("shrinks a word that cannot fit", () => {
    const r = layoutText("Supercalifragilisticexpialidocious", 60, 300, 1000, mono);
    expect(r.fontPx).toBeLessThan(60);
    expect(mono(r.fontPx).measure(r.lines[0])).toBeLessThanOrEqual(300);
  });
  it("shrinks very long text to fit the height", () => {
    const r = layoutText("word ".repeat(400), 50, 600, 300, mono);
    expect(r.lines.length * r.lineHeight).toBeLessThanOrEqual(300 + 1e-6);
  });
  it("keeps emoji and non-Latin text intact", () => {
    const r = layoutText("😂 ニャー 你好 مرحبا", 40, 2000, 1000, mono);
    expect(r.lines.join(" ")).toBe("😂 ニャー 你好 مرحبا");
  });
  it("keeps explicit line breaks", () => {
    expect(layoutText("a\nb", 20, 1000, 1000, mono).lines).toEqual(["a", "b"]);
  });
});

describe("overlay geometry", () => {
  const o = (id: string, z: number, extra: Partial<Overlay> = {}): Overlay => ({ id, kind: "image", image: "/x.png", x: 0.5, y: 0.5, width: 0.2, rotation: 0, opacity: 1, start: 0, end: null, z, text: null, ...extra });
  it("finds the top overlay and respects timing", () => {
    const list = [o("a", 1), o("b", 2), o("c", 3, { start: 5 })];
    expect(hitTest(list, 1, 500, 500, 1000, 1000, () => 1)?.id).toBe("b");
    expect(hitTest(list, 6, 500, 500, 1000, 1000, () => 1)?.id).toBe("c");
    expect(hitTest(list, 1, 10, 10, 1000, 1000, () => 1)).toBeNull();
    expect(isVisible(o("d", 0, { start: 1, end: 2 }), 2)).toBe(false);
  });
  it("hit-tests rotated overlays", () => {
    const bar = o("bar", 1, { width: 0.4, rotation: 90 });
    // 400 x 40 bar rotated 90°: now vertical.
    expect(hitTest([bar], 0, 500, 680, 1000, 1000, () => 0.1)?.id).toBe("bar");
    expect(hitTest([bar], 0, 680, 500, 1000, 1000, () => 0.1)).toBeNull();
  });
  it("meme preset is white Impact-style text with black outline, top and bottom", () => {
    const [top, bottom] = memePreset("TOP", "BOTTOM", 1);
    expect(top.y).toBeLessThan(0.2);
    expect(bottom.y).toBeGreaterThan(0.8);
    expect(top.text).toMatchObject({ font: "anton", color: "#FFFFFF", outline_color: "#000000", uppercase: true });
    expect(bottom.z).toBeGreaterThan(top.z);
  });
});

describe("edit maths", () => {
  const info = sampleInfo();
  it("matches the Rust duration rules", () => {
    const e = initialEdit(info);
    expect(outputLength(info, e)).toBe(12.5);
    expect(outputLength(info, { ...e, speed: { ...e.speed, factor: 2 } })).toBe(6.25);
    expect(outputLength(info, { ...e, trim: { start: 1, end: 5 }, speed: { ...e.speed, factor: 0.5 } })).toBe(8);
    expect(outputLength(info, { ...e, speed: { factor: 2, ranged: true, range: { start: 2, end: 4 }, keep_pitch: true } })).toBe(11.5);
    expect(speedEdit({ ...e.speed, factor: 1 })).toBeNull();
    expect(speedEdit({ ...e.speed, factor: 1.5000001 })?.factor).toBe(1.5);
  });
  it("splits and reorders", () => {
    expect(equalCuts(9, 3)).toEqual([3, 6]);
    expect(moveItem(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
  });
});
