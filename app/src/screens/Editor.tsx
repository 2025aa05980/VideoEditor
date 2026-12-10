import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Player, captionFor, type PlayerHandle } from "../components/Player";
import { ExportPanel } from "../components/ExportPanel";
import { MediaInfoCard } from "../components/MediaInfoCard";
import { OverlayPanel } from "../components/OverlayPanel";
import { api } from "../lib/api";
import { useHistory } from "../lib/history";
import { canvasToPng, ensureFonts } from "../lib/overlay";
import type { JobRequest, MediaInfo, Overlay, OutputSettings, Range, Settings, SpeedEdit } from "../lib/types";
import { formatDuration, formatTime, t } from "../i18n";

export type EditorMode = "meme" | "speed" | "convert" | "trim";

export interface EditState {
  trim: Range | null;
  speed: { factor: number; ranged: boolean; range: Range; keep_pitch: boolean };
  overlays: Overlay[];
}

export function initialEdit(info: MediaInfo): EditState {
  return { trim: null, speed: { factor: 1, ranged: false, range: { start: 0, end: Math.min(info.duration, 2) }, keep_pitch: true }, overlays: [] };
}

export function speedEdit(s: EditState["speed"]): SpeedEdit | null {
  if (Math.abs(s.factor - 1) < 1e-9) return null;
  return { factor: Math.round(s.factor * 10) / 10, range: s.ranged ? s.range : null, keep_pitch: s.keep_pitch };
}

/** Output length after trim and speed (mirrors the Rust calculation). */
export function outputLength(info: MediaInfo, e: EditState): number {
  const start = e.trim?.start ?? 0;
  const len = e.trim ? e.trim.end - e.trim.start : info.duration;
  const sp = speedEdit(e.speed);
  if (!sp) return len;
  if (!sp.range) return len / sp.factor;
  const a = Math.min(Math.max(sp.range.start - start, 0), len);
  const b = Math.min(Math.max(sp.range.end - start, 0), len);
  return len - (b - a) + (b - a) / sp.factor;
}

function isTyping(e: KeyboardEvent) {
  const el = e.target as HTMLElement | null;
  return !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable);
}

interface Props {
  info: MediaInfo;
  mode: EditorMode;
  settings: Settings;
  onSettings: (s: Settings) => void;
  restored?: EditState | null;
  onAutosave: (state: EditState) => void;
}

export function Editor({ info, mode, settings, onSettings, restored, onAutosave }: Props) {
  const h = useHistory<EditState>(restored ?? initialEdit(info));
  const e = h.state;
  const [selected, setSelected] = useState<string | null>(null);
  const player = useRef<PlayerHandle>(null);
  const [now, setNow] = useState(0);

  useEffect(() => { void ensureFonts(); }, []);
  useEffect(() => {
    const id = setTimeout(() => onAutosave(e), 800);
    return () => clearTimeout(id);
  }, [e, onAutosave]);

  const update = useCallback((patch: Partial<EditState>, commit = true) => h.set({ ...h.state, ...patch }, commit), [h]);

  // Keyboard: undo/redo, delete, space to play.
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      const mod = ev.ctrlKey || ev.metaKey;
      if (mod && ev.key.toLowerCase() === "z" && !isTyping(ev)) {
        ev.preventDefault();
        if (ev.shiftKey) h.redo(); else h.undo();
      } else if (mod && ev.key.toLowerCase() === "y" && !isTyping(ev)) {
        ev.preventDefault();
        h.redo();
      } else if ((ev.key === "Delete" || ev.key === "Backspace") && selected && !isTyping(ev)) {
        ev.preventDefault();
        update({ overlays: e.overlays.filter((o) => o.id !== selected) });
        setSelected(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [h, selected, e.overlays, update]);

  const frame = 1 / (info.video?.fps || 30);
  const trim = e.trim;
  const setTrim = (r: Range | null) => update({ trim: r });
  const showOverlays = mode === "meme";
  const showSpeed = mode === "meme" || mode === "speed";
  const showTrim = mode !== "convert";

  const build = useCallback(
    (output: OutputSettings): JobRequest | null => ({
      kind: "export",
      source: info.path,
      trim: e.trim,
      speed: speedEdit(e.speed),
      overlays: e.overlays,
      fast_cut: false,
      output,
    }),
    [info.path, e],
  );

  // Captions become PNGs at the video's full size, drawn by the same code as
  // the preview.
  const prepare = useCallback(
    async (job: JobRequest): Promise<JobRequest> => {
      if (job.kind !== "export") return job;
      await ensureFonts();
      const fw = info.video?.width ?? 1280, fh = info.video?.height ?? 720;
      const overlays: Overlay[] = [];
      for (const o of job.overlays) {
        if (o.kind !== "text" || !o.text) {
          overlays.push(o);
          continue;
        }
        const c = captionFor(o, fw, fh)!;
        const path = await api.saveCaptionPng(await canvasToPng(c.canvas));
        overlays.push({ ...o, image: path, width: c.widthFrac });
      }
      return { ...job, overlays: overlays.filter((o) => o.image) };
    },
    [info],
  );

  // Estimates need real image paths; text overlays are counted once saved.
  const estimateBuild = useCallback(
    (output: OutputSettings) => {
      const j = build(output);
      if (j && j.kind === "export") return { ...j, overlays: j.overlays.filter((o) => o.kind !== "text") } as JobRequest;
      return j;
    },
    [build],
  );
  const hasText = e.overlays.some((o) => o.kind === "text");
  const version = useMemo(() => JSON.stringify([e.trim, e.speed, e.overlays.map((o) => o.kind), hasText]), [e, hasText]);

  const sp = e.speed;
  return (
    <div className="editor">
      <div className="stack">
        <Player
          ref={player}
          info={info}
          overlays={showOverlays ? e.overlays : []}
          selectedId={selected}
          onSelect={showOverlays ? setSelected : undefined}
          onOverlaysChange={showOverlays ? (o, commit) => (commit ? h.set({ ...e, overlays: o }, true) : h.set({ ...e, overlays: o }, false)) : undefined}
          trim={trim}
          speed={showSpeed ? speedEdit(sp) : null}
          band={showSpeed && sp.ranged ? sp.range : null}
          onTime={setNow}
        />
        <div className="row">
          <button onClick={h.undo} disabled={!h.canUndo} aria-keyshortcuts="Control+Z Meta+Z">{t("common.undo")}</button>
          <button onClick={h.redo} disabled={!h.canRedo} aria-keyshortcuts="Control+Shift+Z Meta+Shift+Z">{t("common.redo")}</button>
          <span className="grow" />
          <button onClick={() => api.saveProject({ screen: mode, source: info.path, state: e })}>{t("common.saveProject")}</button>
        </div>
        {showOverlays && <p className="muted small">{t("overlays.position")}</p>}
      </div>
      <div>
        <MediaInfoCard info={info} />
        {showTrim && (
          <section className="panel stack" aria-labelledby="trim-title">
            <h2 id="trim-title">{t("trim.title")}</h2>
            <div className="row">
              <button onClick={() => { const n = player.current?.currentTime() ?? 0; setTrim({ start: Math.min(n, (trim?.end ?? info.duration) - frame), end: trim?.end ?? info.duration }); }}>{t("trim.setStart")}</button>
              <button onClick={() => { const n = player.current?.currentTime() ?? info.duration; setTrim({ start: trim?.start ?? 0, end: Math.max(n, (trim?.start ?? 0) + frame) }); }}>{t("trim.setEnd")}</button>
              {trim && <button className="link" onClick={() => setTrim(null)}>{t("trim.reset")}</button>}
            </div>
            <div className="row small">
              <label className="row">{t("trim.start")}
                <input type="number" step={0.1} min={0} max={info.duration} value={(trim?.start ?? 0).toFixed(2)}
                  onChange={(ev) => { const v = Number(ev.target.value); if (Number.isFinite(v)) setTrim({ start: Math.max(0, v), end: trim?.end ?? info.duration }); }} style={{ width: "6rem" }} />
              </label>
              <label className="row">{t("trim.end")}
                <input type="number" step={0.1} min={0} max={info.duration} value={(trim?.end ?? info.duration).toFixed(2)}
                  onChange={(ev) => { const v = Number(ev.target.value); if (Number.isFinite(v)) setTrim({ start: trim?.start ?? 0, end: Math.min(info.duration, v) }); }} style={{ width: "6rem" }} />
              </label>
            </div>
          </section>
        )}
        {showSpeed && (
          <section className="panel stack" aria-labelledby="speed-title">
            <h2 id="speed-title">{t("speed.title")}</h2>
            <label htmlFor="speed">{t("speed.label", { x: sp.factor.toFixed(1) })}</label>
            <input id="speed" type="range" min={0.5} max={2} step={0.1} value={sp.factor}
              aria-valuetext={`${sp.factor.toFixed(1)}x`}
              onChange={(ev) => update({ speed: { ...sp, factor: Math.round(Number(ev.target.value) * 10) / 10 } })} />
            <div className="row small muted" aria-hidden="true"><span>0.5x</span><span className="grow" /><span>1x</span><span className="grow" /><span>2x</span></div>
            <div className="row">
              {[0.5, 0.8, 1, 1.2, 1.5, 2].map((x) => {
                const v = Math.round(x * 10) / 10;
                return <button key={x} onClick={() => update({ speed: { ...sp, factor: v } })} aria-pressed={sp.factor === v}>{v}x</button>;
              })}
            </div>
            <fieldset className="stack">
              <label className="row"><input type="radio" name="speed-scope" checked={!sp.ranged} onChange={() => update({ speed: { ...sp, ranged: false } })} />{t("speed.whole")}</label>
              <label className="row"><input type="radio" name="speed-scope" checked={sp.ranged} onChange={() => update({ speed: { ...sp, ranged: true } })} />{t("speed.range")}</label>
            </fieldset>
            {sp.ranged && (
              <div className="row">
                <button onClick={() => update({ speed: { ...sp, range: { start: now, end: Math.max(now + frame, sp.range.end) } } })}>{t("speed.rangeFrom")} {formatTime(now, true)}</button>
                <button onClick={() => update({ speed: { ...sp, range: { start: Math.min(sp.range.start, now - frame), end: now } } })}>{t("speed.rangeTo")} {formatTime(now, true)}</button>
                <span className="small muted">{formatTime(sp.range.start, true)}–{formatTime(sp.range.end, true)}</span>
              </div>
            )}
            <label className="row"><input type="checkbox" checked={sp.keep_pitch} onChange={(ev) => update({ speed: { ...sp, keep_pitch: ev.target.checked } })} />{t("speed.keepPitch")}</label>
            <div className="muted small">{t("speed.keepPitch.help")}</div>
            <div>{t("speed.result", { time: formatDuration(outputLength(info, e)) })}</div>
          </section>
        )}
        {showOverlays && (
          <OverlayPanel
            overlays={e.overlays}
            selected={selected}
            onSelect={setSelected}
            onChange={(o, commit = true) => h.set({ ...e, overlays: o }, commit)}
            onCommit={h.commit}
            now={now}
            duration={info.duration}
          />
        )}
        <ExportPanel
          build={hasText ? estimateBuild : build}
          prepare={async (job) => prepare({ ...job, ...(build((job as { output: OutputSettings }).output) as object) } as JobRequest)}
          suggestedName={`${info.file_name.replace(/\.[^.]+$/, "")} ${mode === "meme" ? "meme" : "edit"}`}
          settings={settings}
          onSettings={onSettings}
          version={version}
          defaultFormat={info.video?.codec === "gif" ? "gif" : "mp4"}
        />
      </div>
    </div>
  );
}
