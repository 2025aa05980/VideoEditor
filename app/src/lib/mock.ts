// A stand-in backend used when the page runs outside the desktop app (unit
// tests, and `npm run dev` in a normal browser for UI work). It never touches
// real files.
import type { AppInfo, JobEstimate, MediaInfo, Settings } from "./types";

type Cb = (p: unknown) => void;
const listeners = new Map<string, Set<Cb>>();

export const sampleInfo = (name = "sample clip.mp4"): MediaInfo => ({
  path: `/mock/${name}`,
  file_name: name,
  size_bytes: 12_500_000,
  container: "mov,mp4,m4a,3gp,3g2,mj2",
  duration: 12.5,
  video: { codec: "h264", width: 1280, height: 720, rotation: 0, fps_num: 30, fps_den: 1, fps: 30, variable_frame_rate: false, pix_fmt: "yuv420p", bit_rate: 4_000_000, hdr: false },
  audio: [{ index: 1, codec: "aac", channels: 2, sample_rate: 48000, language: null }],
  notes: [],
});

let settings: Settings = { theme: "system", last_folder: null, show_advanced: false, strip_metadata: true, default_quality: "high" };
let jobN = 0;

function emit(event: string, payload: unknown) {
  listeners.get(event)?.forEach((cb) => cb(payload));
}

export const mockBackend = {
  calls: [] as { cmd: string; args: unknown }[],
  async invoke<T>(cmd: string, args?: unknown): Promise<T> {
    mockBackend.calls.push({ cmd, args });
    const r = (v: unknown) => v as T;
    switch (cmd) {
      case "app_info":
        return r({
          version: "0.1.0", engine_ready: true, engine_error: null, ffmpeg_version: "7.1", encoders: ["libx264"],
          hardware_encoding: false, ai_upscale: false, crashed_last_time: false, recovery: null, settings, os: "mock",
        } satisfies AppInfo);
      case "pick_videos":
        return r({ files: [sampleInfo()], errors: [] });
      case "pick_images":
        return r(["/mock/picture.png"]);
      case "pick_output_file":
        return r({ path: "/mock/out/new file.mp4", replace_confirmed: false });
      case "pick_output_folder":
        return r("/mock/out");
      case "probe_granted":
        return r(sampleInfo());
      case "estimate_job":
        return r({ quality: "high_quality", estimated_bytes: 4_200_000, output_duration: 12.5, warnings: [], actual_cuts: [], output_width: 1280, output_height: 720, uses_hardware: false } satisfies JobEstimate);
      case "start_job": {
        const id = `job${++jobN}`;
        setTimeout(() => emit("job-progress", { id, fraction: 0.5, step: 1, steps: 1, eta_secs: 3, label: "encoding" }), 10);
        setTimeout(() => emit("job-done", { id, outputs: ["/mock/out/new file.mp4"], estimate: { quality: "high_quality" }, fell_back_to_software: false, fell_back_to_fast: false }), 30);
        return r(id);
      }
      case "cancel_job":
        return r(true);
      case "save_caption_png":
        return r(`/mock/tmp/caption-${Date.now()}.png`);
      case "upscale_targets":
        return r(["p1080", "k4", "k5", "k8"]);
      case "get_settings":
        return r(settings);
      case "set_settings":
        settings = (args as { settings: Settings }).settings;
        return r(undefined);
      case "sticker_paths":
        return r([{ name: "wow", path: "/mock/stickers/wow.png" }]);
      default:
        return r(null);
    }
  },
  async listen<T>(event: string, cb: (p: T) => void) {
    if (!listeners.has(event)) listeners.set(event, new Set());
    listeners.get(event)!.add(cb as Cb);
    return () => listeners.get(event)?.delete(cb as Cb);
  },
  emit,
};
