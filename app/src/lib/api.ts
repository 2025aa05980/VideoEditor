// The only bridge to the Rust side. The page sends typed requests; it never
// builds command lines and never names files the person did not pick.
import { invoke as tauriInvoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppInfo,
  Format,
  JobEstimate,
  JobRequest,
  JobResult,
  MediaInfo,
  Opened,
  Progress,
  Settings,
  Sticker,
  UpscaleTarget,
  AppError,
} from "./types";
import { mockBackend } from "./mock";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type Invoke = <T>(cmd: string, args?: Record<string, unknown> | Uint8Array) => Promise<T>;
type Listen = <T>(event: string, cb: (payload: T) => void) => Promise<UnlistenFn>;

let invoke: Invoke = inTauri ? (tauriInvoke as Invoke) : mockBackend.invoke;
let listen: Listen = inTauri
  ? (event, cb) => tauriListen(event, (e) => cb(e.payload as never))
  : mockBackend.listen;

/** For tests: swap in a fake backend. */
export function setBackend(b: { invoke: Invoke; listen: Listen }) {
  invoke = b.invoke;
  listen = b.listen;
}

export function fileSrc(path: string): string {
  return inTauri ? convertFileSrc(path) : path;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  pickVideos: (multiple: boolean) => invoke<Opened>("pick_videos", { multiple }),
  pickImages: () => invoke<string[]>("pick_images"),
  pickOutputFile: (suggestedName: string, format: Format) =>
    invoke<{ path: string; replace_confirmed: boolean } | null>("pick_output_file", { suggestedName, format }),
  pickOutputFolder: () => invoke<string | null>("pick_output_folder"),
  probe: (path: string) => invoke<MediaInfo>("probe_granted", { path }),
  estimate: (job: JobRequest) => invoke<JobEstimate>("estimate_job", { job }),
  startJob: (job: JobRequest) => invoke<string>("start_job", { job }),
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }),
  saveCaptionPng: (bytes: Uint8Array) => invoke<string>("save_caption_png", bytes),
  previewProxy: (path: string) => invoke<string>("preview_proxy", { path }),
  thumbnail: (path: string, time: number) => invoke<string>("thumbnail", { path, time }),
  upscaleTargets: (width: number, height: number) => invoke<UpscaleTarget[]>("upscale_targets", { width, height }),
  upscalePreview: (path: string, time: number, target: UpscaleTarget) =>
    invoke<{ original: string; fast: string; ai: string | null }>("upscale_preview", { path, time, target }),
  saveRecovery: (project: unknown) => invoke<void>("save_recovery", { project }),
  clearRecovery: () => invoke<void>("clear_recovery"),
  saveProject: (project: unknown) => invoke<boolean>("save_project", { project }),
  openProject: () => invoke<unknown | null>("open_project"),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  clearLogs: () => invoke<void>("clear_logs"),
  stickers: () => invoke<Sticker[]>("sticker_paths"),
};

export const events = {
  onProgress: (cb: (p: Progress & { id: string }) => void) => listen("job-progress", cb),
  onDone: (cb: (r: JobResult & { id: string }) => void) => listen("job-done", cb),
  onFailed: (cb: (e: AppError & { id: string }) => void) => listen("job-failed", cb),
  onDrop: (cb: (d: { videos: Opened; images: string[] }) => void) => listen("files-dropped", cb),
  onEngineReady: (cb: () => void) => listen("engine-ready", cb),
  onDragEnter: (cb: () => void) => listen("tauri://drag-enter", cb),
  onDragLeave: (cb: () => void) => listen("tauri://drag-leave", cb),
};
