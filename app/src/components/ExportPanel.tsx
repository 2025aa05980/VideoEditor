import { useEffect, useState } from "react";
import { api } from "../lib/api";
import type { Format, JobEstimate, JobRequest, OutputSettings, Quality, Settings } from "../lib/types";
import { isAppError } from "../lib/types";
import { formatBytes, formatDuration, t } from "../i18n";
import { errorText, useJobs } from "./JobDialog";

interface Props {
  /** Build the job for given output settings. */
  build: (out: OutputSettings) => JobRequest | null;
  /** Last step before running: e.g. render captions to PNG files. */
  prepare?: (job: JobRequest) => Promise<JobRequest>;
  formats?: Format[];
  defaultFormat?: Format;
  suggestedName: string;
  showResolution?: boolean;
  settings: Settings;
  onSettings: (s: Settings) => void;
  /** Bumps whenever the edit changes, to refresh the estimate. */
  version: unknown;
  label?: string;
}

export function ExportPanel({ build, prepare, formats = ["mp4", "mov", "mkv", "webm", "gif"], defaultFormat = "mp4", suggestedName, showResolution = true, settings, onSettings, version, label }: Props) {
  const { run, busy } = useJobs();
  const [format, setFormat] = useState<Format>(defaultFormat);
  const [quality, setQuality] = useState<Quality>(settings.default_quality ?? "high");
  const [maxShort, setMaxShort] = useState<number | null>(null);
  const [encoder, setEncoder] = useState<string>("auto");
  const [kbps, setKbps] = useState<string>("");
  const [estimate, setEstimate] = useState<JobEstimate | null>(null);
  const [estError, setEstError] = useState<string | null>(null);
  const [estimating, setEstimating] = useState(false);
  const [runError, setRunError] = useState<string | null>(null);

  const output = (path: string, overwrite = true): OutputSettings => ({
    path,
    format,
    quality,
    max_short_side: maxShort,
    strip_metadata: settings.strip_metadata,
    overwrite_confirmed: overwrite,
    encoder: encoder === "auto" ? null : encoder,
    video_kbps: kbps.trim() && Number(kbps) > 0 ? Math.round(Number(kbps)) : null,
  });

  // Tell the person what they will get before they commit.
  useEffect(() => {
    const job = build(output(""));
    if (!job) {
      setEstimate(null);
      return;
    }
    setEstimating(true);
    const h = setTimeout(() => {
      api.estimate(job).then(
        (e) => { setEstimate(e); setEstError(null); setEstimating(false); },
        (e) => { setEstimate(null); setEstError(errorText(e)); setEstimating(false); },
      );
    }, 350);
    return () => clearTimeout(h);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version, format, quality, maxShort, encoder, kbps, settings.strip_metadata]);

  const save = async () => {
    setRunError(null);
    try {
      const picked = await api.pickOutputFile(suggestedName, format);
      if (!picked) return;
      let job = build(output(picked.path, picked.replace_confirmed));
      if (!job) return;
      if (prepare) job = await prepare(job);
      await run(job);
    } catch (e) {
      setRunError(isAppError(e) ? errorText(e) : t("error.internal"));
    }
  };

  const id = (s: string) => `export-${s}`;
  return (
    <section className="panel stack" aria-labelledby={id("title")}>
      <h2 id={id("title")}>{t("export.title")}</h2>
      <label htmlFor={id("format")}>{t("export.format")}</label>
      <select id={id("format")} value={format} onChange={(e) => setFormat(e.target.value as Format)}>
        {formats.map((f) => <option key={f} value={f}>{f.toUpperCase()}</option>)}
      </select>
      {format === "gif" && <div className="muted small">{t("export.gifHint")}</div>}
      <fieldset className="stack">
        <legend>{t("export.quality")}</legend>
        {(["original", "high", "small"] as Quality[]).map((q) => (
          <label key={q} className="row">
            <input type="radio" name={id("quality")} checked={quality === q} onChange={() => { setQuality(q); onSettings({ ...settings, default_quality: q }); }} />
            {t(`export.quality.${q}`)}
          </label>
        ))}
      </fieldset>
      {showResolution && (
        <>
          <label htmlFor={id("res")}>{t("export.resolution")}</label>
          <select id={id("res")} value={maxShort ?? ""} onChange={(e) => setMaxShort(e.target.value ? Number(e.target.value) : null)}>
            <option value="">{t("export.resolution.original")}</option>
            <option value="1080">{t("export.resolution.1080")}</option>
            <option value="720">{t("export.resolution.720")}</option>
            <option value="480">{t("export.resolution.480")}</option>
          </select>
        </>
      )}
      <label className="row">
        <input type="checkbox" checked={settings.strip_metadata} onChange={(e) => onSettings({ ...settings, strip_metadata: e.target.checked })} />
        {t("export.stripMetadata")}
      </label>
      <label className="row">
        <input type="checkbox" checked={settings.show_advanced} onChange={(e) => onSettings({ ...settings, show_advanced: e.target.checked })} />
        {t("common.advanced")}
      </label>
      {settings.show_advanced && (
        <div className="stack">
          <label htmlFor={id("enc")}>{t("export.encoder")}</label>
          <select id={id("enc")} value={encoder} onChange={(e) => setEncoder(e.target.value)}>
            <option value="auto">{t("export.encoder.auto")}</option>
            <option value="software">{t("export.encoder.software")}</option>
          </select>
          <label htmlFor={id("kbps")}>{t("export.bitrate")}</label>
          <input id={id("kbps")} type="number" min={100} max={400000} value={kbps} onChange={(e) => setKbps(e.target.value)} />
        </div>
      )}
      <div aria-live="polite" className="stack">
        {estimating && <div className="muted">{t("export.estimating")}</div>}
        {estimate && !estimating && (
          <>
            <div className={`statement ${estimate.quality}`}>{t(`export.statement.${estimate.quality}`)}</div>
            <div>{t("export.estimate", { size: formatBytes(estimate.estimated_bytes), time: formatDuration(estimate.output_duration) })}</div>
            {estimate.warnings.map((w) => <div key={w} className="warning">{t(`warning.${w}`)}</div>)}
          </>
        )}
        {estError && <div className="error" role="alert">{estError}</div>}
        {runError && <div className="error" role="alert">{runError}</div>}
      </div>
      <button className="primary" onClick={save} disabled={busy || !!estError || !build(output(""))}>{label ?? t("export.save")}</button>
    </section>
  );
}
