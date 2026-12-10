import { useEffect, useState } from "react";
import { ExportPanel } from "../components/ExportPanel";
import { MediaInfoCard } from "../components/MediaInfoCard";
import { errorText } from "../components/JobDialog";
import { api, fileSrc } from "../lib/api";
import type { MediaInfo, Settings, UpscaleMode, UpscaleTarget } from "../lib/types";
import { t } from "../i18n";

const LABELS: Record<UpscaleTarget, string> = { p720: "720p", p1080: "1080p", k4: "4K", k5: "5K", k8: "8K" };

export function Upscale({ info, settings, onSettings, aiAvailable }: { info: MediaInfo; settings: Settings; onSettings: (s: Settings) => void; aiAvailable: boolean }) {
  const [targets, setTargets] = useState<UpscaleTarget[]>([]);
  const [target, setTarget] = useState<UpscaleTarget | null>(null);
  const [mode, setMode] = useState<UpscaleMode>("fast");
  const [preview, setPreview] = useState<{ original: string; fast: string; ai: string | null } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const v = info.video;

  useEffect(() => {
    if (!v) return;
    api.upscaleTargets(v.width, v.height).then((ts) => { setTargets(ts); setTarget(ts[0] ?? null); });
  }, [v]);

  const showPreview = async () => {
    if (!target) return;
    setLoading(true);
    setError(null);
    try {
      setPreview(await api.upscalePreview(info.path, info.duration / 2, target));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="editor">
      <section className="stack" aria-labelledby="up-title">
        <h2 id="up-title">{t("upscale.title")}</h2>
        {targets.length === 0 ? <p>{t("upscale.none")}</p> : (
          <>
            <fieldset className="row">
              <legend>{t("upscale.target")}</legend>
              {targets.map((x) => (
                <label key={x} className="row"><input type="radio" name="target" checked={target === x} onChange={() => { setTarget(x); setPreview(null); }} />{LABELS[x]}</label>
              ))}
            </fieldset>
            <fieldset className="stack">
              <legend>{t("upscale.mode")}</legend>
              <label className="row"><input type="radio" name="mode" checked={mode === "fast"} onChange={() => setMode("fast")} />{t("upscale.mode.fast")}</label>
              <label className="row"><input type="radio" name="mode" checked={mode === "ai"} onChange={() => setMode("ai")} />{t("upscale.mode.ai")}</label>
            </fieldset>
            {mode === "ai" && !aiAvailable && <div className="warning">{t("upscale.aiUnavailable")}</div>}
            {(target === "k5" || target === "k8") && <div className="warning">{t("upscale.warnLarge")}</div>}
            <div className="row"><button onClick={showPreview} disabled={!target || loading}>{loading ? t("common.loading") : t("upscale.preview")}</button></div>
            {error && <div className="error" role="alert">{error}</div>}
            {preview && (
              <div className="compare">
                <figure><img src={fileSrc(preview.original)} alt={t("upscale.before")} style={{ imageRendering: "pixelated" }} /><figcaption>{t("upscale.before")}</figcaption></figure>
                <figure><img src={fileSrc(preview.fast)} alt={t("upscale.fastAfter")} /><figcaption>{t("upscale.fastAfter")}</figcaption></figure>
                {preview.ai && <figure><img src={fileSrc(preview.ai)} alt={t("upscale.aiAfter")} /><figcaption>{t("upscale.aiAfter")}</figcaption></figure>}
              </div>
            )}
          </>
        )}
      </section>
      <div>
        <MediaInfoCard info={info} />
        <ExportPanel
          build={(output) => (target ? { kind: "upscale", source: info.path, target, mode, output } : null)}
          formats={["mp4", "mov", "mkv", "webm"]}
          suggestedName={`${info.file_name.replace(/\.[^.]+$/, "")} ${target ? LABELS[target] : ""}`}
          settings={settings}
          onSettings={onSettings}
          version={JSON.stringify([target, mode])}
          showResolution={false}
        />
      </div>
    </div>
  );
}
