import { t } from "../i18n";

export type Tool = "meme" | "split" | "merge" | "speed" | "upscale" | "convert";
const TOOLS: { id: Tool; icon: string }[] = [
  { id: "meme", icon: "💬" },
  { id: "split", icon: "✂️" },
  { id: "merge", icon: "🔗" },
  { id: "speed", icon: "⏩" },
  { id: "upscale", icon: "🔍" },
  { id: "convert", icon: "🔄" },
];

export function Home({ onTool, onOpenProject, dropActive, engineReady }: { onTool: (t: Tool) => void; onOpenProject: () => void; dropActive: boolean; engineReady: boolean }) {
  return (
    <div className="home">
      <h1>{t("home.title")}</h1>
      <p className="muted">{t("app.offline")}</p>
      {!engineReady && <p role="status">{t("app.starting")}</p>}
      <div className="tools">
        {TOOLS.map((x) => (
          <button key={x.id} className="tool" onClick={() => onTool(x.id)} disabled={!engineReady}>
            <span className="icon" aria-hidden="true">{x.icon}</span>
            <strong>{t(`home.tool.${x.id}`)}</strong>
            <span className="muted">{t(`home.tool.${x.id}.desc`)}</span>
          </button>
        ))}
      </div>
      <div className={`dropzone ${dropActive ? "active" : ""}`}>{t("home.drop")}</div>
      <p><button className="link" onClick={onOpenProject}>{t("home.openProject")}</button></p>
    </div>
  );
}
