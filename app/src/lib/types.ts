// TypeScript mirror of the Rust types in src-tauri/core (serde shapes).

export type ErrorCode = string;
export interface AppError {
  code: ErrorCode;
  detail?: string;
}

export interface VideoInfo {
  codec: string;
  width: number;
  height: number;
  rotation: number;
  fps_num: number;
  fps_den: number;
  fps: number;
  variable_frame_rate: boolean;
  pix_fmt: string;
  bit_rate: number | null;
  hdr: boolean;
}
export interface AudioInfo {
  index: number;
  codec: string;
  channels: number;
  sample_rate: number;
  language: string | null;
}
export interface MediaInfo {
  path: string;
  file_name: string;
  size_bytes: number;
  container: string;
  duration: number;
  video: VideoInfo | null;
  audio: AudioInfo[];
  notes: string[];
}

export type Format = "mp4" | "mov" | "mkv" | "webm" | "gif";
export const FORMATS: Format[] = ["mp4", "mov", "mkv", "webm", "gif"];
export type Quality = "original" | "high" | "small";
export type QualityStatement = "no_reencode" | "high_quality" | "smaller";

export interface Range {
  start: number;
  end: number;
}

export interface OutputSettings {
  path: string;
  format: Format;
  quality: Quality;
  max_short_side?: number | null;
  strip_metadata: boolean;
  overwrite_confirmed: boolean;
  encoder?: string | null;
  video_kbps?: number | null;
}

export interface SpeedEdit {
  factor: number;
  range?: Range | null;
  keep_pitch: boolean;
}

export type OverlayKind = "text" | "image" | "sticker";
export interface TextStyle {
  text: string;
  font: string;
  size: number;
  color: string;
  outline_color: string;
  outline: number;
  shadow: boolean;
  align: string;
  uppercase: boolean;
}
export interface Overlay {
  id: string;
  kind: OverlayKind;
  image: string;
  x: number;
  y: number;
  width: number;
  rotation: number;
  opacity: number;
  start: number;
  end: number | null;
  z: number;
  text: TextStyle | null;
  /** UI only: sticker display name. */
  label?: string;
}

export interface ExportJob {
  source: string;
  trim?: Range | null;
  speed?: SpeedEdit | null;
  overlays: Overlay[];
  fast_cut: boolean;
  output: OutputSettings;
}
export type SplitMode = { mode: "at_times"; times: number[] } | { mode: "equal_parts"; count: number };
export type SplitJob = {
  source: string;
  fast_cut: boolean;
  output_folder: string;
  base_name: string;
  format: Format;
  quality: Quality;
  strip_metadata: boolean;
  overwrite_confirmed: boolean;
} & SplitMode;
export type Fit = "letterbox" | "crop";
export interface MergeTarget {
  width: number;
  height: number;
  fps_num: number;
  fps_den: number;
}
export interface MergeJob {
  clips: string[];
  target: MergeTarget | null;
  fit: Fit;
  output: OutputSettings;
}
export type UpscaleTarget = "p720" | "p1080" | "k4" | "k5" | "k8";
export type UpscaleMode = "fast" | "ai";
export interface UpscaleJob {
  source: string;
  target: UpscaleTarget;
  mode: UpscaleMode;
  output: OutputSettings;
}

export type JobRequest =
  | ({ kind: "export" } & ExportJob)
  | ({ kind: "split" } & SplitJob)
  | ({ kind: "merge" } & MergeJob)
  | ({ kind: "upscale" } & UpscaleJob);

export interface JobEstimate {
  quality: QualityStatement;
  estimated_bytes: number;
  output_duration: number;
  warnings: string[];
  actual_cuts: number[];
  output_width: number;
  output_height: number;
  uses_hardware: boolean;
}

export interface Progress {
  fraction: number;
  step: number;
  steps: number;
  eta_secs: number | null;
  label: string;
  /** Set when the job runs in parts (AI upscaling). */
  part?: number | null;
  parts?: number | null;
}

export interface JobResult {
  outputs: string[];
  estimate: JobEstimate;
  fell_back_to_software: boolean;
  fell_back_to_fast: boolean;
}

export interface Settings {
  theme: "system" | "light" | "dark";
  last_folder: string | null;
  show_advanced: boolean;
  strip_metadata: boolean;
  default_quality: Quality;
}

export interface AppInfo {
  version: string;
  engine_ready: boolean;
  engine_error: AppError | null;
  ffmpeg_version: string;
  encoders: string[];
  hardware_encoding: boolean;
  ai_upscale: boolean;
  crashed_last_time: boolean;
  recovery: unknown | null;
  settings: Settings;
  os: string;
}

export interface Opened {
  files: MediaInfo[];
  errors: { file_name: string; error: AppError }[];
}

export interface Sticker {
  name: string;
  path: string;
}

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && typeof (e as AppError).code === "string";
}
