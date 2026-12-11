import { t } from "../i18n";
import type { Progress } from "./types";

/** Says what the counter counts: parts of the video for AI upscaling, otherwise steps. */
export function progressCounter(p: Progress | null): string {
  if (!p) return "";
  if (p.part && p.parts && p.parts > 1) return `, ${t("job.part", { part: p.part, parts: p.parts })}`;
  if (p.steps > 1) return ` (${t("job.stepOf", { step: p.step, steps: p.steps })})`;
  return "";
}
