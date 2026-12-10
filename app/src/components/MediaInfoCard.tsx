import type { MediaInfo } from "../lib/types";
import { formatBytes, formatTime, locale, t } from "../i18n";

export function MediaInfoCard({ info }: { info: MediaInfo }) {
  const v = info.video;
  return (
    <section className="panel" aria-label={info.file_name}>
      <h2 style={{ wordBreak: "break-all" }}>{info.file_name}</h2>
      <dl className="info small">
        <dt>{t("info.duration")}</dt><dd>{formatTime(info.duration, true)}</dd>
        <dt>{t("info.size")}</dt><dd>{formatBytes(info.size_bytes)}</dd>
        {v && (<><dt>{t("info.resolution")}</dt><dd>{v.width} × {v.height}</dd></>)}
        {v && (<><dt>{t("info.fps")}</dt><dd>{new Intl.NumberFormat(locale, { maximumFractionDigits: 2 }).format(v.fps)}</dd></>)}
        {v && (<><dt>{t("info.codec")}</dt><dd>{v.codec.toUpperCase()}</dd></>)}
        <dt>{t("info.audio")}</dt>
        <dd>{info.audio.length ? t("info.audio.tracks", { n: info.audio.length, codec: info.audio[0].codec.toUpperCase() }) : t("info.audio.none")}</dd>
      </dl>
      {info.notes.filter((n) => n !== "no_audio").map((n) => <p key={n} className="warning small">{t(`info.note.${n}`)}</p>)}
    </section>
  );
}
