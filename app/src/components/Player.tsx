import { forwardRef, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { api, fileSrc } from "../lib/api";
import { clamp, drawOverlays, hitTest, renderCaption, styleKey } from "../lib/overlay";
import type { MediaInfo, Overlay, Range, SpeedEdit } from "../lib/types";
import { formatTime, t } from "../i18n";

export interface PlayerHandle {
  currentTime(): number;
  seek(t: number): void;
  pause(): void;
}

interface Props {
  info: MediaInfo;
  overlays?: Overlay[];
  selectedId?: string | null;
  onSelect?: (id: string | null) => void;
  onOverlaysChange?: (o: Overlay[], commit: boolean) => void;
  trim?: Range | null;
  speed?: SpeedEdit | null;
  markers?: number[];
  band?: Range | null;
  onTime?: (t: number) => void;
}

/** Caption bitmaps and loaded pictures, shared by preview and export. */
const captionCache = new Map<string, { canvas: HTMLCanvasElement; widthFrac: number }>();
const imageCache = new Map<string, HTMLImageElement>();

export function captionFor(o: Overlay, frameW: number, frameH: number) {
  if (!o.text) return null;
  const key = styleKey(o.text, frameW, frameH);
  let c = captionCache.get(key);
  if (!c) {
    c = renderCaption(o.text, frameW, frameH);
    if (captionCache.size > 200) captionCache.clear();
    captionCache.set(key, c);
  }
  return c;
}

export function clearCaptionCache() {
  captionCache.clear();
}

export const Player = forwardRef<PlayerHandle, Props>(function Player(
  { info, overlays = [], selectedId = null, onSelect, onOverlaysChange, trim, speed, markers = [], band, onTime },
  ref,
) {
  const video = useRef<HTMLVideoElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const [src, setSrc] = useState(() => fileSrc(info.path));
  const [usingProxy, setUsingProxy] = useState(false);
  const [preparing, setPreparing] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(trim?.start ?? 0);
  const [rect, setRect] = useState({ x: 0, y: 0, w: 0, h: 0 });
  const [, setImagesLoaded] = useState(0);
  const drag = useRef<{ id: string; dx: number; dy: number; moved: boolean } | null>(null);
  const fw = info.video?.width ?? 1280;
  const fh = info.video?.height ?? 720;
  const frame = 1 / (info.video?.fps || 30);

  useEffect(() => {
    setSrc(fileSrc(info.path));
    setUsingProxy(false);
  }, [info.path]);

  useImperativeHandle(ref, () => ({
    currentTime: () => video.current?.currentTime ?? 0,
    seek: (t: number) => {
      if (video.current) video.current.currentTime = clamp(t, 0, info.duration);
      setTime(t);
    },
    pause: () => video.current?.pause(),
  }));

  // Text overlays take their width from the rendered caption.
  const effective = useMemo(
    () => overlays.map((o) => (o.kind === "text" ? { ...o, width: captionFor(o, fw, fh)?.widthFrac ?? o.width } : o)),
    [overlays, fw, fh],
  );

  const bitmap = useCallback(
    (o: Overlay): CanvasImageSource | null => {
      if (o.kind === "text") return captionFor(o, fw, fh)?.canvas ?? null;
      let img = imageCache.get(o.image);
      if (!img) {
        img = new Image();
        img.onload = () => setImagesLoaded((n) => n + 1);
        img.src = fileSrc(o.image);
        imageCache.set(o.image, img);
      }
      return img.complete && img.naturalWidth > 0 ? img : null;
    },
    [fw, fh],
  );
  const aspect = useCallback(
    (o: Overlay) => {
      const b = bitmap(o) as HTMLCanvasElement | HTMLImageElement | null;
      if (!b) return 1;
      const w = "naturalWidth" in b ? b.naturalWidth : b.width;
      const h = "naturalHeight" in b ? b.naturalHeight : b.height;
      return w > 0 ? h / w : 1;
    },
    [bitmap],
  );

  // Keep the canvas exactly over the picture area of the video element.
  const layout = useCallback(() => {
    const v = video.current;
    if (!v) return;
    const ew = v.clientWidth, eh = v.clientHeight;
    const vw = v.videoWidth || fw, vh = v.videoHeight || fh;
    const s = Math.min(ew / vw, eh / vh);
    const w = vw * s, h = vh * s;
    setRect({ x: v.offsetLeft + (ew - w) / 2, y: v.offsetTop + (eh - h) / 2, w, h });
  }, [fw, fh]);
  useEffect(() => {
    const ro = new ResizeObserver(layout);
    if (video.current) ro.observe(video.current);
    return () => ro.disconnect();
  }, [layout]);

  const draw = useCallback(() => {
    const c = canvas.current;
    if (!c || rect.w === 0) return;
    const dpr = window.devicePixelRatio || 1;
    const cw = Math.round(rect.w * dpr), ch = Math.round(rect.h * dpr);
    if (c.width !== cw || c.height !== ch) {
      c.width = cw;
      c.height = ch;
    }
    const ctx = c.getContext("2d");
    if (!ctx) return;
    drawOverlays(ctx, effective, video.current?.currentTime ?? time, cw, ch, bitmap, aspect, selectedId);
  }, [rect, effective, time, bitmap, aspect, selectedId]);

  useEffect(draw, [draw]);

  // While playing: follow the clock, apply speed and the trim loop. Uses
  // requestAnimationFrame, so a slow machine drops preview frames instead
  // of freezing the window.
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const v = video.current;
      if (v) {
        const now = v.currentTime;
        if (trim && (now >= trim.end || now < trim.start - 0.05)) {
          v.currentTime = trim.start;
        }
        const f = speed?.factor ?? 1;
        const inRange = !speed?.range || (now >= speed.range.start && now < speed.range.end);
        const rate = inRange ? f : 1;
        if (Math.abs(v.playbackRate - rate) > 1e-3) v.playbackRate = rate;
        const pp = v as HTMLVideoElement & { preservesPitch?: boolean; webkitPreservesPitch?: boolean };
        const keep = speed?.keep_pitch ?? true;
        if (pp.preservesPitch !== keep) {
          pp.preservesPitch = keep;
          pp.webkitPreservesPitch = keep;
        }
        setTime(now);
        onTime?.(now);
      }
      draw();
      if (playing) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing, trim, speed, draw, onTime]);

  const onError = async () => {
    if (usingProxy || preparing) return;
    setPreparing(true);
    try {
      const p = await api.previewProxy(info.path);
      setSrc(fileSrc(p));
      setUsingProxy(true);
    } catch {
      /* the player stays empty; editing and export still work */
    } finally {
      setPreparing(false);
    }
  };

  const toggle = () => {
    const v = video.current;
    if (!v) return;
    if (v.paused) {
      if (trim && (v.currentTime >= trim.end - 0.01 || v.currentTime < trim.start)) v.currentTime = trim.start;
      void v.play().catch(() => undefined);
    } else v.pause();
  };
  const step = (d: number) => {
    const v = video.current;
    if (!v) return;
    v.pause();
    v.currentTime = clamp(v.currentTime + d, 0, info.duration);
    setTime(v.currentTime);
    onTime?.(v.currentTime);
  };

  // Overlay dragging.
  const toCanvas = (e: React.PointerEvent) => {
    const r = canvas.current!.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    return { px: (e.clientX - r.left) * dpr, py: (e.clientY - r.top) * dpr, cw: r.width * dpr, ch: r.height * dpr };
  };
  const onPointerDown = (e: React.PointerEvent) => {
    if (!onSelect) return;
    const { px, py, cw, ch } = toCanvas(e);
    const hit = hitTest(effective, video.current?.currentTime ?? time, px, py, cw, ch, aspect);
    onSelect(hit?.id ?? null);
    if (hit && onOverlaysChange) {
      drag.current = { id: hit.id, dx: px / cw - hit.x, dy: py / ch - hit.y, moved: false };
      canvas.current?.setPointerCapture(e.pointerId);
    }
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d || !onOverlaysChange) return;
    const { px, py, cw, ch } = toCanvas(e);
    d.moved = true;
    onOverlaysChange(
      overlays.map((o) => (o.id === d.id ? { ...o, x: clamp(px / cw - d.dx, -0.5, 1.5), y: clamp(py / ch - d.dy, -0.5, 1.5) } : o)),
      false,
    );
  };
  const onPointerUp = () => {
    if (drag.current?.moved && onOverlaysChange) onOverlaysChange(overlays, true);
    drag.current = null;
  };
  const onCanvasKey = (e: React.KeyboardEvent) => {
    if (!selectedId || !onOverlaysChange) return;
    const d = e.shiftKey ? 0.05 : 0.01;
    const move: Record<string, [number, number]> = { ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] };
    const m = move[e.key];
    if (!m) return;
    e.preventDefault();
    onOverlaysChange(overlays.map((o) => (o.id === selectedId ? { ...o, x: clamp(o.x + m[0], -0.5, 1.5), y: clamp(o.y + m[1], -0.5, 1.5) } : o)), true);
  };

  const pct = (x: number) => `${(x / info.duration) * 100}%`;

  return (
    <div>
      <div className="player" ref={wrap}>
        <video
          ref={video}
          src={src}
          preload="auto"
          playsInline
          onLoadedMetadata={() => {
            layout();
            if (trim && video.current) video.current.currentTime = trim.start;
          }}
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onSeeked={draw}
          onError={onError}
          aria-label={info.file_name}
        />
        <canvas
          ref={canvas}
          tabIndex={onSelect ? 0 : -1}
          role="img"
          aria-label={t("player.canvas")}
          style={{ left: rect.x, top: rect.y, width: rect.w, height: rect.h }}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={onPointerUp}
          onKeyDown={onCanvasKey}
        />
        {(preparing || usingProxy) && <div className="notice" role="status">{preparing ? t("player.preparing") : t("player.lowQuality")}</div>}
      </div>
      <div className="controls">
        <button onClick={() => step(-frame)} aria-label={t("player.frameBack")} title={t("player.frameBack")}>⏮</button>
        <button className="primary" onClick={toggle} aria-label={playing ? t("player.pause") : t("player.play")}>{playing ? "⏸" : "▶"}</button>
        <button onClick={() => step(frame)} aria-label={t("player.frameForward")} title={t("player.frameForward")}>⏭</button>
        <div className="timeline">
          {trim && <div className="range-band" style={{ left: pct(trim.start), width: pct(trim.end - trim.start) }} />}
          {band && <div className="range-band" style={{ left: pct(band.start), width: pct(band.end - band.start), background: "var(--mint)", top: "-0.7rem" }} />}
          {markers.map((m) => <div key={m} className="marker" style={{ left: pct(m) }} />)}
          <input
            type="range"
            min={0}
            max={info.duration}
            step={frame}
            value={time}
            aria-label={t("player.seek")}
            aria-valuetext={formatTime(time, true)}
            onChange={(e) => {
              const v = Number(e.target.value);
              if (video.current) video.current.currentTime = v;
              setTime(v);
              onTime?.(v);
            }}
          />
        </div>
        <span className="time" aria-hidden="true">{formatTime(time, true)} / {formatTime(info.duration, true)}</span>
      </div>
    </div>
  );
});
