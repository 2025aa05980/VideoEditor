import { useEffect, useRef, useState } from "react";
import { Player, type PlayerHandle } from "../components/Player";
import { MediaInfoCard } from "../components/MediaInfoCard";
import { errorText, useJobs } from "../components/JobDialog";
import { api } from "../lib/api";
import { useHistory } from "../lib/history";
import type { Format, JobEstimate, JobRequest, MediaInfo, Quality, Settings } from "../lib/types";
import { formatTime, t } from "../i18n";

export interface SplitState {
  cuts: number[];
  equal: number | null;
  fast: boolean;
}

export function equalCuts(duration: number, n: number): number[] {
  return Array.from({ length: n - 1 }, (_, i) => (duration * (i + 1)) / n);
}

export function Split({ info, settings, restored, onAutosave }: { info: MediaInfo; settings: Settings; restored?: SplitState | null; onAutosave: (s: SplitState) => void }) {
  const h = useHistory<SplitState>(restored ?? { cuts: [], equal: null, fast: false });
  const s = h.state;
  const player = useRef<PlayerHandle>(null);
  const { run, busy } = useJobs();
  const [base, setBase] = useState(info.file_name.replace(/\.[^.]+$/, ""));
  const [format, setFormat] = useState<Format>("mp4");
  const [quality, setQuality] = useState<Quality>("high");
  const [estimate, setEstimate] = useState<JobEstimate | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [replace, setReplace] = useState(false);
  const frame = 1 / (info.video?.fps || 30);
  const cuts = s.equal ? equalCuts(info.duration, s.equal) : s.cuts;

  useEffect(() => { const id = setTimeout(() => onAutosave(s), 800); return () => clearTimeout(id); }, [s, onAutosave]);

  const job = (folder: string, overwrite = false): JobRequest | null => {
    if (cuts.length === 0) return null;
    const common = { kind: "split" as const, source: info.path, fast_cut: s.fast, output_folder: folder, base_name: base, format, quality: s.fast ? ("original" as Quality) : quality, strip_metadata: settings.strip_metadata, overwrite_confirmed: overwrite };
    return s.equal ? { ...common, mode: "equal_parts", count: s.equal } : { ...common, mode: "at_times", times: cuts };
  };

  useEffect(() => {
    const j = job("/");
    setError(null);
    if (!j) { setEstimate(null); return; }
    const id = setTimeout(() => api.estimate(j).then(setEstimate, (e) => { setEstimate(null); setError(errorText(e)); }), 300);
    return () => clearTimeout(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [s, base, format, quality]);

  const save = async () => {
    setError(null);
    try {
      const folder = await api.pickOutputFolder();
      if (!folder) return;
      await run(job(folder, replace)!);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <div className="editor">
      <div className="stack">
        <Player ref={player} info={info} markers={estimate?.actual_cuts.slice(1, -1) ?? cuts} />
        <div className="row">
          <button className="primary" onClick={() => { const n = player.current?.currentTime() ?? 0; if (n > frame && n < info.duration - frame) h.set({ ...s, equal: null, cuts: [...s.cuts, n].sort((a, b) => a - b) }); }}>{t("split.cutHere")}</button>
          <button onClick={h.undo} disabled={!h.canUndo}>{t("common.undo")}</button>
          <button onClick={h.redo} disabled={!h.canRedo}>{t("common.redo")}</button>
        </div>
        <p className="muted small">{t("split.trimInstead")}</p>
      </div>
      <div>
        <MediaInfoCard info={info} />
        <section className="panel stack" aria-labelledby="split-title">
          <h2 id="split-title">{t("split.title")}</h2>
          <label className="row"><input type="checkbox" checked={s.equal !== null} onChange={(e) => h.set({ ...s, equal: e.target.checked ? 2 : null })} />{t("split.equal")}</label>
          {s.equal !== null && (
            <label className="row">{t("split.parts")}<input type="number" min={2} max={100} value={s.equal} onChange={(e) => h.set({ ...s, equal: Math.max(2, Math.min(100, Number(e.target.value) || 2)) })} style={{ width: "5rem" }} /></label>
          )}
          <h3 className="small">{t("split.cuts")}</h3>
          {cuts.length === 0 ? <p className="muted small">{t("split.noCuts")}</p> : (
            <ul className="layers">
              {cuts.map((c, i) => (
                <li key={`${c}-${i}`}>
                  <button className="name" onClick={() => player.current?.seek(c)}>{formatTime(c, true)}</button>
                  {s.equal === null && <button className="danger" aria-label={`${t("common.remove")} ${formatTime(c, true)}`} onClick={() => h.set({ ...s, cuts: s.cuts.filter((_, j) => j !== i) })}>✕</button>}
                </li>
              ))}
            </ul>
          )}
          <fieldset className="stack">
            <label className="row"><input type="radio" name="cutmode" checked={!s.fast} onChange={() => h.set({ ...s, fast: false })} />{t("split.exact")}</label>
            <label className="row"><input type="radio" name="cutmode" checked={s.fast} onChange={() => h.set({ ...s, fast: true })} />{t("split.fast")}</label>
          </fieldset>
          <label htmlFor="split-base">{t("split.baseName")}</label>
          <input id="split-base" type="text" value={base} maxLength={150} onChange={(e) => setBase(e.target.value)} />
          <div className="row">
            <label className="row">{t("export.format")}
              <select value={format} onChange={(e) => setFormat(e.target.value as Format)}>
                {(["mp4", "mov", "mkv", "webm"] as Format[]).map((f) => <option key={f} value={f}>{f.toUpperCase()}</option>)}
              </select>
            </label>
            {!s.fast && (
              <label className="row">{t("export.quality")}
                <select value={quality} onChange={(e) => setQuality(e.target.value as Quality)}>
                  {(["original", "high", "small"] as Quality[]).map((q) => <option key={q} value={q}>{t(`export.quality.${q}`)}</option>)}
                </select>
              </label>
            )}
          </div>
          <label className="row"><input type="checkbox" checked={replace} onChange={(e) => setReplace(e.target.checked)} />{t("split.replace")}</label>
          <div aria-live="polite" className="stack">
            {estimate && <div className={`statement ${estimate.quality}`}>{t(`export.statement.${estimate.quality}`)}</div>}
            {estimate?.warnings.map((w) => <div key={w} className="warning">{t(`warning.${w}`)}</div>)}
            {error && <div className="error" role="alert">{error}</div>}
          </div>
          <button className="primary" disabled={busy || cuts.length === 0 || !!error} onClick={save}>{t("split.pickFolder")}</button>
        </section>
      </div>
    </div>
  );
}
