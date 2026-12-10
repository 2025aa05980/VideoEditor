import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import { App } from "../App";
import { mockBackend } from "../lib/mock";
import { setBackend } from "../lib/api";
import { t } from "../i18n";

async function a11y(container: HTMLElement) {
  const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
  return r.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
}

beforeEach(() => { mockBackend.calls.length = 0; });
afterEach(cleanup);

describe("journeys (mock backend)", () => {
  it("home is accessible and every tool is a keyboard-reachable button", async () => {
    const { container } = render(<App />);
    await screen.findByText(t("home.title"));
    await waitFor(() => expect((screen.getByRole("button", { name: new RegExp(t("home.tool.meme")) }) as HTMLButtonElement).disabled).toBe(false));
    for (const k of ["meme", "split", "merge", "speed", "upscale", "convert"]) {
      expect(screen.getByRole("button", { name: new RegExp(t(`home.tool.${k}`).replace(/[()]/g, ".")) })).toBeTruthy();
    }
    expect(await a11y(container)).toEqual([]);
  });

  it("make a captioned, sped-up meme and export it", async () => {
    const { container } = render(<App />);
    const btn = await screen.findByRole("button", { name: new RegExp(t("home.tool.meme")) });
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await act(async () => { fireEvent.click(btn); });
    await screen.findByText(t("overlays.memePreset"));
    fireEvent.click(screen.getByText(t("overlays.memePreset")));
    expect(screen.getAllByText(/Text: TOP TEXT|Text: BOTTOM TEXT/).length).toBe(2);
    // Undo removes both captions in one step; redo brings them back.
    fireEvent.click(screen.getByRole("button", { name: t("common.undo") }));
    expect(screen.queryByText(/Text: TOP TEXT/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: t("common.redo") }));
    expect(screen.getByText(/Text: TOP TEXT/)).toBeTruthy();
    // Keyboard undo too.
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(screen.queryByText(/Text: TOP TEXT/)).toBeNull();
    fireEvent.keyDown(window, { key: "z", ctrlKey: true, shiftKey: true });
    expect(screen.getByText(/Text: TOP TEXT/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "1.5x" }));
    expect(screen.getByText(t("speed.label", { x: "1.5" }))).toBeTruthy();
    expect(await a11y(container)).toEqual([]);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: t("export.save") })); });
    await screen.findByText(t("job.done"));
    const start = mockBackend.calls.find((c) => c.cmd === "start_job")!.args as { job: { kind: string; speed: { factor: number }; overlays: { kind: string; image: string }[]; output: { strip_metadata: boolean } } };
    expect(start.job.kind).toBe("export");
    expect(start.job.speed.factor).toBe(1.5);
    expect(start.job.overlays).toHaveLength(2);
    // Captions were rendered to PNG files before export, never sent as text commands.
    for (const o of start.job.overlays) expect(o.image).toMatch(/caption-.*\.png$/);
    expect(mockBackend.calls.filter((c) => c.cmd === "save_caption_png")).toHaveLength(2);
    expect(start.job.output.strip_metadata).toBe(true);
    // The statement can briefly render twice while a new estimate replaces the old one.
    expect(screen.getAllByText(t("export.statement.high_quality")).length).toBeGreaterThan(0);
  });

  it("speed slider stays within 0.5x–2x in 0.1 steps", async () => {
    render(<App />);
    const btn = await screen.findByRole("button", { name: new RegExp(t("home.tool.speed")) });
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await act(async () => { fireEvent.click(btn); });
    const slider = (await screen.findByLabelText(/Speed:/)) as HTMLInputElement;
    expect([slider.min, slider.max, slider.step]).toEqual(["0.5", "2", "0.1"]);
  });

  it("upscale shows only larger targets and the large-size warning", async () => {
    render(<App />);
    const btn = await screen.findByRole("button", { name: /upscale/ });
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await act(async () => { fireEvent.click(btn); });
    await screen.findByLabelText("8K");
    expect(screen.queryByLabelText("720p")).toBeNull();
    fireEvent.click(screen.getByLabelText("8K"));
    expect(screen.getByText(t("upscale.warnLarge"))).toBeTruthy();
  });

  it("cancel button sends cancel for the running job", async () => {
    render(<App />);
    const btn = await screen.findByRole("button", { name: new RegExp(t("home.tool.convert")) });
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await act(async () => { fireEvent.click(btn); });
    // Make the job hang so we can cancel it.
    const realInvoke = mockBackend.invoke;
    const slow = (async (cmd: string, args?: unknown) => {
      if (cmd === "start_job") return "slowjob";
      return realInvoke(cmd, args);
    }) as typeof mockBackend.invoke;
    setBackend({ invoke: slow, listen: mockBackend.listen });
    try {
      await act(async () => { fireEvent.click(screen.getByRole("button", { name: t("export.save") })); });
      const cancel = await screen.findByRole("button", { name: t("job.cancel") });
      await act(async () => { fireEvent.click(cancel); });
      expect(mockBackend.calls.some((c) => c.cmd === "cancel_job")).toBe(true);
      await act(async () => { mockBackend.emit("job-failed", { id: "slowjob", code: "cancelled" }); });
      await screen.findByRole("heading", { name: t("job.cancelled") });
    } finally {
      setBackend({ invoke: realInvoke, listen: mockBackend.listen });
    }
  });
});
