import { useState } from "react";
import licences from "../../../THIRD_PARTY_LICENSES.md?raw";
import brand from "../../../brand.json";
import { api } from "../lib/api";
import type { AppInfo } from "../lib/types";
import { t } from "../i18n";

export function About({ info }: { info: AppInfo | null }) {
  const [cleared, setCleared] = useState(false);
  const state = (b: boolean) => (b ? t("about.available") : t("about.unavailable"));
  return (
    <article className="stack" aria-labelledby="about-title">
      <h1 id="about-title">{brand.name}</h1>
      <p><em>{brand.tagline}</em></p>
      <p>{t("about.version", { v: info?.version ?? "" })}</p>
      <p>{t("about.ffmpeg", { v: info?.ffmpeg_version ?? "" })}</p>
      <p>{t("about.hardware", { state: state(!!info?.hardware_encoding) })}</p>
      <p>{t("about.ai", { state: state(!!info?.ai_upscale) })}</p>
      <p>{t("about.privacy")}</p>
      <div className="row">
        <button onClick={async () => { await api.clearLogs(); setCleared(true); }}>{t("about.clearLogs")}</button>
        {cleared && <span role="status">{t("about.logsCleared")}</span>}
      </div>
      <h2>{t("about.licences")}</h2>
      <pre className="licences" tabIndex={0}>{licences}</pre>
    </article>
  );
}
