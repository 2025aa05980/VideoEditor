import guide from "../../../docs/USER_GUIDE.md?raw";
import { Markdown } from "../lib/markdown";
import { t } from "../i18n";

const shots = import.meta.glob("../../../docs/images/*.png", { eager: true, query: "?url", import: "default" }) as Record<string, string>;
const images = Object.fromEntries(Object.entries(shots).map(([k, v]) => [k.split("/").pop()!, v]));

export function Help() {
  return (
    <article className="help" aria-label={t("help.title")}>
      <Markdown text={guide} images={images} />
    </article>
  );
}
