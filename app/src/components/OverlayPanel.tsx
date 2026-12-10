import { useEffect, useState } from "react";
import { api, fileSrc } from "../lib/api";
import { FONTS, memePreset, memeStyle, newId } from "../lib/overlay";
import type { Overlay, Sticker, TextStyle } from "../lib/types";
import { formatTime, t } from "../i18n";
import { errorText } from "./JobDialog";

interface Props {
  overlays: Overlay[];
  selected: string | null;
  onSelect: (id: string | null) => void;
  onChange: (o: Overlay[], commit?: boolean) => void;
  onCommit: () => void;
  now: number;
  duration: number;
}

function label(o: Overlay): string {
  if (o.kind === "text") return t("overlays.kind.text", { text: o.text?.text.split("\n")[0] || "…" });
  if (o.kind === "sticker") return t("overlays.kind.sticker", { name: o.label ?? "" });
  return `${t("overlays.kind.image")}: ${o.image.split(/[\\/]/).pop()}`;
}

export function OverlayPanel({ overlays, selected, onSelect, onChange, onCommit, now, duration }: Props) {
  const [stickers, setStickers] = useState<Sticker[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => { api.stickers().then(setStickers, () => setStickers([])); }, []);

  const topZ = overlays.reduce((m, o) => Math.max(m, o.z), 0);
  const add = (list: Overlay[]) => {
    onChange([...overlays, ...list]);
    onSelect(list[list.length - 1].id);
  };
  const addText = () =>
    add([{ id: newId("t"), kind: "text", image: "", x: 0.5, y: 0.5, width: 0.5, rotation: 0, opacity: 1, start: 0, end: null, z: topZ + 1, text: { ...memeStyle(t("overlays.newText")), uppercase: false, size: 0.08 } }]);
  const addPicture = async () => {
    setError(null);
    try {
      const paths = await api.pickImages();
      if (paths.length) add(paths.map((p, i) => ({ id: newId("i"), kind: "image", image: p, x: 0.5, y: 0.5, width: 0.3, rotation: 0, opacity: 1, start: 0, end: null, z: topZ + 1 + i, text: null })));
    } catch (e) {
      setError(errorText(e));
    }
  };
  const addSticker = (s: Sticker) =>
    add([{ id: newId("s"), kind: "sticker", image: s.path, x: 0.8, y: 0.25, width: 0.22, rotation: 0, opacity: 1, start: 0, end: null, z: topZ + 1, text: null, label: s.name }]);

  // Layer list shows the front-most first.
  const ordered = [...overlays].sort((a, b) => b.z - a.z);
  const move = (id: string, dir: 1 | -1) => {
    const i = ordered.findIndex((o) => o.id === id);
    const j = i - dir;
    if (j < 0 || j >= ordered.length) return;
    const a = ordered[i], b = ordered[j];
    onChange(overlays.map((o) => (o.id === a.id ? { ...o, z: b.z } : o.id === b.id ? { ...o, z: a.z } : o)));
  };
  const sel = overlays.find((o) => o.id === selected) ?? null;
  const patch = (p: Partial<Overlay>, commit = true) => sel && onChange(overlays.map((o) => (o.id === sel.id ? { ...o, ...p } : o)), commit);
  const patchText = (p: Partial<TextStyle>, commit = true) => sel?.text && patch({ text: { ...sel.text, ...p } }, commit);
  // Sliders change live and record one undo step when released.
  const live = { onPointerUp: onCommit, onKeyUp: onCommit, onBlur: onCommit };

  return (
    <section className="panel stack" aria-labelledby="ov-title">
      <h2 id="ov-title">{t("overlays.title")}</h2>
      <button className="primary" onClick={() => add(memePreset(t("overlays.topText"), t("overlays.bottomText"), topZ + 1))}>{t("overlays.memePreset")}</button>
      <div className="row">
        <button onClick={addText}>{t("overlays.addText")}</button>
        <button onClick={addPicture}>{t("overlays.addImage")}</button>
      </div>
      {error && <div className="error" role="alert">{error}</div>}
      {stickers.length > 0 && (
        <details>
          <summary>{t("overlays.stickers")}</summary>
          <div className="stickers">
            {stickers.map((s) => (
              <button key={s.path} onClick={() => addSticker(s)} aria-label={s.name} title={s.name}>
                <img src={fileSrc(s.path)} alt="" />
              </button>
            ))}
          </div>
        </details>
      )}
      <h3 className="small">{t("overlays.layers")}</h3>
      {ordered.length === 0 ? (
        <p className="muted small">{t("overlays.empty")}</p>
      ) : (
        <ul className="layers">
          {ordered.map((o, i) => (
            <li key={o.id} className={o.id === selected ? "selected" : ""}>
              <button className="name" onClick={() => onSelect(o.id)} aria-pressed={o.id === selected}>{label(o)}</button>
              <button onClick={() => move(o.id, 1)} disabled={i === 0} aria-label={`${t("common.moveUp")}: ${label(o)}`}>↑</button>
              <button onClick={() => move(o.id, -1)} disabled={i === ordered.length - 1} aria-label={`${t("common.moveDown")}: ${label(o)}`}>↓</button>
              <button className="danger" onClick={() => { onChange(overlays.filter((x) => x.id !== o.id)); if (selected === o.id) onSelect(null); }} aria-label={`${t("common.remove")}: ${label(o)}`}>✕</button>
            </li>
          ))}
        </ul>
      )}
      {sel && (
        <div className="stack" aria-label={label(sel)}>
          {sel.text && (
            <>
              <label htmlFor="ov-text">{t("overlays.text")}</label>
              <textarea id="ov-text" value={sel.text.text} maxLength={2000} onChange={(e) => patchText({ text: e.target.value }, false)} onBlur={onCommit} />
              <label htmlFor="ov-font">{t("overlays.font")}</label>
              <select id="ov-font" value={sel.text.font} onChange={(e) => patchText({ font: e.target.value })}>
                {FONTS.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
              </select>
              <label htmlFor="ov-size">{t("overlays.size")}</label>
              <input id="ov-size" type="range" min={0.03} max={0.25} step={0.005} value={sel.text.size} onChange={(e) => patchText({ size: Number(e.target.value) }, false)} {...live} />
              <div className="row">
                <label className="row">{t("overlays.color")} <input type="color" value={sel.text.color} onChange={(e) => patchText({ color: e.target.value })} /></label>
                <label className="row">{t("overlays.outlineColor")} <input type="color" value={sel.text.outline_color} onChange={(e) => patchText({ outline_color: e.target.value })} /></label>
              </div>
              <label htmlFor="ov-outline">{t("overlays.outline")}</label>
              <input id="ov-outline" type="range" min={0} max={0.2} step={0.01} value={sel.text.outline} onChange={(e) => patchText({ outline: Number(e.target.value) }, false)} {...live} />
              <div className="row">
                <label className="row"><input type="checkbox" checked={sel.text.shadow} onChange={(e) => patchText({ shadow: e.target.checked })} />{t("overlays.shadow")}</label>
                <label className="row"><input type="checkbox" checked={sel.text.uppercase} onChange={(e) => patchText({ uppercase: e.target.checked })} />{t("overlays.uppercase")}</label>
              </div>
            </>
          )}
          {!sel.text && (
            <>
              <label htmlFor="ov-width">{t("overlays.width")}</label>
              <input id="ov-width" type="range" min={0.03} max={1.5} step={0.01} value={sel.width} onChange={(e) => patch({ width: Number(e.target.value) }, false)} {...live} />
            </>
          )}
          <label htmlFor="ov-opacity">{t("overlays.opacity")}</label>
          <input id="ov-opacity" type="range" min={0} max={1} step={0.05} value={1 - sel.opacity} aria-valuetext={`${Math.round((1 - sel.opacity) * 100)}%`} onChange={(e) => patch({ opacity: Math.round((1 - Number(e.target.value)) * 100) / 100 }, false)} {...live} />
          <label htmlFor="ov-rot">{t("overlays.rotation")}</label>
          <input id="ov-rot" type="range" min={-180} max={180} step={1} value={sel.rotation} aria-valuetext={`${sel.rotation}°`} onChange={(e) => patch({ rotation: Number(e.target.value) }, false)} {...live} />
          <div className="row">
            <button onClick={() => patch({ start: Math.min(now, sel.end ?? duration) })}>{t("overlays.appear")} {formatTime(now, true)}</button>
            <span className="small muted">{formatTime(sel.start, true)}</span>
          </div>
          <div className="row">
            <button onClick={() => now > sel.start && patch({ end: now })}>{t("overlays.disappear")} {formatTime(now, true)}</button>
            <span className="small muted">{sel.end === null ? t("overlays.untilEnd") : formatTime(sel.end, true)}</span>
            {sel.end !== null && <button className="link" onClick={() => patch({ end: null })}>{t("overlays.untilEnd")}</button>}
          </div>
        </div>
      )}
    </section>
  );
}
