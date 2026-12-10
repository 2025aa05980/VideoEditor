// jsdom lacks a few browser APIs the app uses.
class RO { observe() {} unobserve() {} disconnect() {} }
(globalThis as unknown as { ResizeObserver: unknown }).ResizeObserver = RO;
if (!window.matchMedia) {
  window.matchMedia = ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as unknown as typeof window.matchMedia;
}
// A minimal 2D context: text is measured as 0.6 em per character.
HTMLCanvasElement.prototype.getContext = function () {
  const ctx = {
    canvas: this,
    font: "10px sans-serif",
    measureText(s: string) {
      const px = Number(/(\d+(?:\.\d+)?)px/.exec(ctx.font)?.[1] ?? 10);
      return { width: [...s].length * px * 0.6 };
    },
  } as Record<string, unknown>;
  for (const f of ["fillText", "strokeText", "save", "restore", "translate", "rotate", "drawImage", "clearRect", "strokeRect", "setLineDash"]) ctx[f] = () => {};
  return ctx;
} as unknown as typeof HTMLCanvasElement.prototype.getContext;
HTMLMediaElement.prototype.play = () => Promise.resolve();
HTMLMediaElement.prototype.pause = () => {};
HTMLCanvasElement.prototype.toBlob = function (cb: BlobCallback) {
  cb(new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])], { type: "image/png" }));
};
if (!document.fonts) (document as unknown as { fonts: unknown }).fonts = { load: () => Promise.resolve([]) };
