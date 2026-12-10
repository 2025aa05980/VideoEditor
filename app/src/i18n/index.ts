// All user-facing text lives in en.json so other languages can be added by
// dropping in another file with the same keys.
import en from "./en.json";

export type Key = keyof typeof en;
const strings: Record<string, string> = en;

export function t(key: Key | string, params: Record<string, string | number> = {}): string {
  const s = strings[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (_, k) => (params[k] !== undefined ? String(params[k]) : `{${k}}`));
}

export function hasKey(key: string): boolean {
  return key in strings;
}

/** Numbers and sizes follow the system's locale settings. */
export const locale = typeof navigator !== "undefined" ? navigator.language : "en";

export function formatBytes(n: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  const num = new Intl.NumberFormat(locale, { maximumFractionDigits: v < 10 && i > 0 ? 1 : 0 }).format(v);
  return `${num} ${units[i]}`;
}

/** 83.5 -> "1:23.5"; 3725 -> "1:02:05" */
export function formatTime(secs: number, withTenths = false): string {
  if (!Number.isFinite(secs) || secs < 0) secs = 0;
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  const sStr = withTenths ? s.toFixed(1).padStart(4, "0") : Math.floor(s).toString().padStart(2, "0");
  return h > 0 ? `${h}:${m.toString().padStart(2, "0")}:${sStr}` : `${m}:${sStr}`;
}

export function formatDuration(secs: number): string {
  if (secs < 60) return t("common.seconds", { n: new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(secs) });
  return formatTime(secs);
}
