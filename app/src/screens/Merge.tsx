import { useEffect, useState } from "react";
import { ExportPanel } from "../components/ExportPanel";
import { errorText } from "../components/JobDialog";
import { api, fileSrc } from "../lib/api";
import { useHistory } from "../lib/history";
import type { Fit, MediaInfo, MergeTarget, Settings } from "../lib/types";
import { formatDuration, formatTime, t } from "../i18n";

export interface MergeState {
  clips: MediaInfo[];
  fit: Fit;
  size: "first" | "p720" | "p1080" | "vertical";
}

const SIZES: Record<string, [number, number] | null> = { first: null, p720: [1280, 720], p1080: [1920, 1080], vertical: [1080, 1920] };

export function moveItem<T>(list: T[], from: number, to: number): T[] {
  const a = [...list];
  const [x] = a.splice(from, 1);
  a.splice(to, 0, x);
  return a;
}

function Thumb({ info }: { info: MediaInfo }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => { api.thumbnail(info.path, Math.min(1, info.duration / 2)).then((p) => setSrc(fileSrc(p)), () => setSrc(null)); }, [info.path, info.duration]);
  return src ? <img src={src} alt="" /> : <img alt="" />;
}

export function Merge({ initial, settings, onSettings, restored, onAutosave }: { initial: MediaInfo[]; settings: Settings; onSettings: (s: Settings) => void; restored?: MergeState | null; onAutosave: (s: MergeState) => void }) {
  const h = useHistory<MergeState>(restored ?? { clips: initial, fit: "letterbox", size: "first" });
  const s = h.state;
  const [dragging, setDragging] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => { const id = setTimeout(() => onAutosave(s), 800); return () => clearTimeout(id); }, [s, onAutosave]);

  const add = async () => {
    setError(null);
    try {
      const r = await api.pickVideos(true);
      if (r.files.length) h.set({ ...s, clips: [...s.clips, ...r.files] });
      if (r.errors.length) setError(r.errors.map((e) => t("error.openFailed", { name: e.file_name, message: errorText(e.error) })).join(" "));
    } catch (e) {
      setError(errorText(e));
    }
  };
  const first = s.clips[0]?.video;
  const target = (): MergeTarget | null => {
    const sz = SIZES[s.size];
    if (!sz || !first) return null;
    return { width: sz[0], height: sz[1], fps_num: first.fps_num, fps_den: first.fps_den };
  };
  const total = s.clips.reduce((a, c) => a + c.duration, 0);

  return (
    <div className="editor">
      <section className="stack" aria-labelledby="merge-title">
        <h2 id="merge-title">{t("merge.title")}</h2>
        {s.clips.length === 0 && <p className="muted">{t("merge.empty")}</p>}
        <ol className="cliplist">
          {s.clips.map((c, i) => (
            <li key={`${c.path}-${i}`} draggable className={dragging === i ? "dragging" : ""}
              onDragStart={() => setDragging(i)} onDragEnd={() => setDragging(null)}
              onDragOver={(e) => e.preventDefault()}
              onDrop={(e) => { e.preventDefault(); if (dragging !== null && dragging !== i) h.set({ ...s, clips: moveItem(s.clips, dragging, i) }); setDragging(null); }}>
              <Thumb info={c} />
              <span className="grow">{t("merge.clip", { n: i + 1, name: c.file_name, time: formatTime(c.duration) })}
                {c.video && <span className="muted small"> · {c.video.width}×{c.video.height}{c.audio.length ? "" : ` · ${t("info.audio.none")}`}</span>}</span>
              <button onClick={() => h.set({ ...s, clips: moveItem(s.clips, i, i - 1) })} disabled={i === 0} aria-label={`${t("common.moveUp")}: ${c.file_name}`}>↑</button>
              <button onClick={() => h.set({ ...s, clips: moveItem(s.clips, i, i + 1) })} disabled={i === s.clips.length - 1} aria-label={`${t("common.moveDown")}: ${c.file_name}`}>↓</button>
              <button className="danger" onClick={() => h.set({ ...s, clips: s.clips.filter((_, j) => j !== i) })} aria-label={`${t("common.remove")}: ${c.file_name}`}>✕</button>
            </li>
          ))}
        </ol>
        <div className="row">
          <button className="primary" onClick={add}>{t("merge.add")}</button>
          <button onClick={h.undo} disabled={!h.canUndo}>{t("common.undo")}</button>
          <button onClick={h.redo} disabled={!h.canRedo}>{t("common.redo")}</button>
          <span className="grow" />
          <span>{t("merge.total", { time: formatDuration(total) })}</span>
        </div>
        {error && <div className="error" role="alert">{error}</div>}
      </section>
      <div>
        <section className="panel stack">
          <fieldset className="stack">
            <legend>{t("merge.fit")}</legend>
            {(["letterbox", "crop"] as Fit[]).map((f) => (
              <label key={f} className="row"><input type="radio" name="fit" checked={s.fit === f} onChange={() => h.set({ ...s, fit: f })} />{t(`merge.fit.${f}`)}</label>
            ))}
          </fieldset>
          <label htmlFor="merge-size">{t("merge.size")}</label>
          <select id="merge-size" value={s.size} onChange={(e) => h.set({ ...s, size: e.target.value as MergeState["size"] })}>
            {Object.keys(SIZES).map((k) => <option key={k} value={k}>{t(`merge.size.${k}`)}</option>)}
          </select>
        </section>
        <ExportPanel
          build={(output) => (s.clips.length >= 2 ? { kind: "merge", clips: s.clips.map((c) => c.path), target: target(), fit: s.fit, output } : null)}
          suggestedName="joined clips"
          settings={settings}
          onSettings={onSettings}
          version={JSON.stringify([s.clips.map((c) => c.path), s.fit, s.size])}
          showResolution={false}
        />
      </div>
    </div>
  );
}
