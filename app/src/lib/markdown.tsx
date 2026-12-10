// A tiny Markdown renderer for the bundled help and licence text (headings,
// paragraphs, lists, images from the app bundle). It never renders HTML from
// the text, so nothing in it can run.
import type { ReactNode } from "react";

export function Markdown({ text, images = {} }: { text: string; images?: Record<string, string> }) {
  const out: ReactNode[] = [];
  let list: string[] = [];
  const flush = () => {
    if (list.length) out.push(<ul key={`ul${out.length}`}>{list.map((l, i) => <li key={i}>{inline(l)}</li>)}</ul>);
    list = [];
  };
  for (const raw of text.split("\n")) {
    const line = raw.trimEnd();
    const h = /^(#{1,3}) (.*)$/.exec(line);
    const img = /^!\[(.*)\]\((.*)\)$/.exec(line);
    if (h) {
      flush();
      const lvl = h[1].length + 1;
      out.push(lvl === 2 ? <h2 key={out.length}>{h[2]}</h2> : lvl === 3 ? <h3 key={out.length}>{h[2]}</h3> : <h4 key={out.length}>{h[2]}</h4>);
    } else if (/^\s*[-*] /.test(line) || /^\s*\d+\. /.test(line)) {
      list.push(line.replace(/^\s*([-*]|\d+\.) /, ""));
    } else if (img) {
      flush();
      const src = images[img[2].split("/").pop() ?? ""];
      if (src) out.push(<img key={out.length} src={src} alt={img[1]} style={{ maxWidth: "100%", borderRadius: "0.5rem" }} />);
    } else if (line.trim() === "") {
      flush();
    } else {
      flush();
      out.push(<p key={out.length}>{inline(line)}</p>);
    }
  }
  flush();
  return <>{out}</>;
}

function inline(s: string): ReactNode[] {
  return s.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, i) =>
    part.startsWith("**") ? <strong key={i}>{part.slice(2, -2)}</strong> : part.startsWith("`") ? <code key={i}>{part.slice(1, -1)}</code> : part,
  );
}
