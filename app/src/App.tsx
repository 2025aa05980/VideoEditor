import { useCallback, useEffect, useState } from "react";
import brand from "../../brand.json";
import iconUrl from "../../src-tauri/icons/128x128.png";
import { JobProvider, errorText } from "./components/JobDialog";
import { Modal } from "./components/Modal";
import { api, events } from "./lib/api";
import type { AppInfo, MediaInfo, Opened, Settings } from "./lib/types";
import { t } from "./i18n";
import { Home, type Tool } from "./screens/Home";
import { Editor, type EditState } from "./screens/Editor";
import { Split, type SplitState } from "./screens/Split";
import { Merge, type MergeState } from "./screens/Merge";
import { Upscale } from "./screens/Upscale";
import { Help } from "./screens/Help";
import { About } from "./screens/About";

type Screen =
  | { name: "home" }
  | { name: "help" }
  | { name: "about" }
  | { name: "tool"; tool: Tool; files: MediaInfo[]; restored?: unknown };

interface Recovery {
  tool: Tool;
  sources: string[];
  state: unknown;
}

const DEFAULT_SETTINGS: Settings = { theme: "system", last_folder: null, show_advanced: false, strip_metadata: true, default_quality: "high" };

function applyTheme(theme: Settings["theme"]) {
  const dark = theme === "dark" || (theme === "system" && window.matchMedia?.("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

export function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [settings, setSettingsState] = useState<Settings>(DEFAULT_SETTINGS);
  const [screen, setScreen] = useState<Screen>({ name: "home" });
  const [error, setError] = useState<string | null>(null);
  const [recovery, setRecovery] = useState<Recovery | null>(null);
  const [dropActive, setDropActive] = useState(false);

  const loadInfo = useCallback(async () => {
    const i = await api.appInfo();
    setInfo(i);
    setSettingsState(i.settings);
    return i;
  }, []);

  useEffect(() => {
    void loadInfo().then((i) => {
      const r = i.recovery as Recovery | null;
      if (i.crashed_last_time && r && Array.isArray(r.sources) && r.sources.length) setRecovery(r);
    });
    const subs = [
      events.onEngineReady(() => void loadInfo()),
      events.onDrop((d) => { setDropActive(false); onOpened(d.videos, null); }),
      events.onDragEnter(() => setDropActive(true)),
      events.onDragLeave(() => setDropActive(false)),
    ];
    return () => {
      subs.forEach((p) => p.then((u) => u()));
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    applyTheme(settings.theme);
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    const on = () => applyTheme(settings.theme);
    mq?.addEventListener?.("change", on);
    return () => mq?.removeEventListener?.("change", on);
  }, [settings.theme]);

  const setSettings = (s: Settings) => {
    setSettingsState(s);
    void api.setSettings(s);
  };

  const onOpened = (o: Opened, tool: Tool | null) => {
    if (o.errors.length) setError(o.errors.map((e) => t("error.openFailed", { name: e.file_name, message: errorText(e.error) })).join("\n"));
    else setError(null);
    if (!o.files.length) return;
    setScreen((cur) => {
      if (cur.name === "tool" && cur.tool === "merge" && tool === null) {
        return { ...cur, files: [...cur.files, ...o.files], restored: undefined };
      }
      const chosen: Tool = tool ?? (o.files.length > 1 ? "merge" : "meme");
      return { name: "tool", tool: chosen, files: o.files };
    });
  };

  const openTool = async (tool: Tool) => {
    setError(null);
    try {
      const o = await api.pickVideos(tool === "merge");
      onOpened(o, tool);
    } catch (e) {
      setError(errorText(e));
    }
  };

  const restore = async (r: Recovery) => {
    setRecovery(null);
    try {
      const files = await Promise.all(r.sources.map((s) => api.probe(s)));
      setScreen({ name: "tool", tool: r.tool, files, restored: r.state });
    } catch (e) {
      setError(errorText(e));
    }
  };

  const openProject = async () => {
    try {
      const p = (await api.openProject()) as { screen?: Tool; source?: string; sources?: string[]; state?: unknown } | null;
      if (!p) return;
      const sources = p.sources ?? (p.source ? [p.source] : []);
      await restore({ tool: (p.screen as Tool) ?? "meme", sources, state: p.state });
    } catch (e) {
      setError(errorText(e));
    }
  };

  const autosave = useCallback(
    (tool: Tool, sources: string[]) => (state: unknown) => void api.saveRecovery({ tool, sources, state }).catch(() => undefined),
    [],
  );

  const goHome = () => {
    setScreen({ name: "home" });
    void api.clearRecovery();
  };

  const body = () => {
    switch (screen.name) {
      case "home":
        return <Home onTool={openTool} onOpenProject={openProject} dropActive={dropActive} engineReady={!!info?.engine_ready} />;
      case "help":
        return <Help />;
      case "about":
        return <About info={info} />;
      case "tool": {
        const f = screen.files[0];
        const save = autosave(screen.tool, screen.files.map((x) => x.path));
        switch (screen.tool) {
          case "merge":
            return <Merge key={screen.files.map((x) => x.path).join("|")} initial={screen.files} settings={settings} onSettings={setSettings} restored={screen.restored as MergeState | undefined} onAutosave={save as (s: MergeState) => void} />;
          case "split":
            return <Split key={f.path} info={f} settings={settings} restored={screen.restored as SplitState | undefined} onAutosave={save as (s: SplitState) => void} />;
          case "upscale":
            return <Upscale key={f.path} info={f} settings={settings} onSettings={setSettings} aiAvailable={!!info?.ai_upscale} />;
          default:
            return <Editor key={`${screen.tool}-${f.path}`} info={f} mode={screen.tool === "convert" ? "convert" : screen.tool === "speed" ? "speed" : "meme"} settings={settings} onSettings={setSettings} restored={screen.restored as EditState | undefined} onAutosave={save as (s: EditState) => void} />;
        }
      }
    }
  };

  return (
    <JobProvider>
      <div className="app">
        <header className="topbar">
          <div className="brand"><img src={iconUrl} alt="" />{brand.name}</div>
          <span className="tagline">{brand.tagline}</span>
          <span className="grow" />
          {screen.name !== "home" && <button onClick={goHome}>{t("common.back")}</button>}
          <button onClick={() => setScreen({ name: "help" })}>{t("home.help")}</button>
          <button onClick={() => setScreen({ name: "about" })}>{t("home.about")}</button>
          <label className="sr-only" htmlFor="theme">{t("home.theme")}</label>
          <select id="theme" value={settings.theme} onChange={(e) => setSettings({ ...settings, theme: e.target.value as Settings["theme"] })} title={t("home.theme")}>
            <option value="system">{t("home.theme.system")}</option>
            <option value="light">{t("home.theme.light")}</option>
            <option value="dark">{t("home.theme.dark")}</option>
          </select>
        </header>
        <main>
          {error && <div className="error" role="alert" style={{ whiteSpace: "pre-line", marginBottom: "1rem" }}>{error}</div>}
          {info?.engine_error && <div className="error" role="alert">{errorText(info.engine_error)}</div>}
          {body()}
        </main>
      </div>
      {recovery && (
        <Modal title={t("recover.title")} onClose={() => { setRecovery(null); void api.clearRecovery(); }}>
          <p>{t("recover.body")}</p>
          <div className="row">
            <button className="primary" onClick={() => restore(recovery)}>{t("recover.yes")}</button>
            <button onClick={() => { setRecovery(null); void api.clearRecovery(); }}>{t("recover.no")}</button>
          </div>
        </Modal>
      )}
    </JobProvider>
  );
}
