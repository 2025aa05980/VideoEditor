import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// Vitest runs from app/; the stylesheet is read as text (CSS imports are
// stubbed out in tests).
const css = readFileSync(join(process.cwd(), "src/styles/app.css"), "utf8");
import { Modal } from "../components/Modal";

afterEach(cleanup);

describe("dialogs", () => {
  it("trap Tab inside and close on Escape", () => {
    const onClose = vi.fn();
    render(<Modal title="Test" onClose={onClose}><button>first</button><button>last</button></Modal>);
    const first = screen.getByText("first"), last = screen.getByText("last");
    expect(document.activeElement).toBe(first);
    last.focus();
    fireEvent.keyDown(document, { key: "Tab" });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(document, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(last);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});

// jsdom cannot compute colour contrast, so check the theme colours directly
// against WCAG 2.1 AA: 4.5:1 for text, 3:1 for focus rings and large text.
function lum(hex: string) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
const ratio = (a: string, b: string) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };

function theme(block: string) {
  const vars: Record<string, string> = {};
  for (const m of block.matchAll(/--([a-z-]+):\s*(#[0-9a-f]{6})/gi)) vars[m[1]] = m[2].toLowerCase();
  return vars;
}
function refs(block: string, vars: Record<string, string>) {
  for (const m of block.matchAll(/--([a-z-]+):\s*var\(--([a-z-]+)\)/gi)) vars[m[1]] = vars[m[2]];
  return vars;
}

describe("colour contrast (WCAG AA)", () => {
  it("reads the stylesheet", () => { expect(css.length).toBeGreaterThan(1000); });
  const lightBlock = css.slice(0, css.indexOf("}"));
  const light = refs(lightBlock, theme(lightBlock));
  const darkStart = css.indexOf("--bg", css.indexOf("}"));
  const darkBlock = css.slice(darkStart, css.indexOf("}", darkStart));
  const dark = refs(darkBlock, { ...light, ...theme(darkBlock) });
  for (const [name, v] of [["light", light], ["dark", dark]] as const) {
    it(`${name} theme`, () => {
      for (const bg of ["bg", "panel"]) {
        expect(ratio(v.text, v[bg]), `text on ${bg}`).toBeGreaterThanOrEqual(4.5);
        expect(ratio(v.muted, v[bg]), `muted on ${bg}`).toBeGreaterThanOrEqual(4.5);
        expect(ratio(v.danger, v[bg]), `danger on ${bg}`).toBeGreaterThanOrEqual(4.5);
        expect(ratio(v.ok, v[bg]), `ok on ${bg}`).toBeGreaterThanOrEqual(4.5);
        expect(ratio(v.focus, v[bg]), `focus ring on ${bg}`).toBeGreaterThanOrEqual(3);
      }
      expect(ratio(v["accent-text"], v.accent), "primary button").toBeGreaterThanOrEqual(4.5);
    });
  }
});
