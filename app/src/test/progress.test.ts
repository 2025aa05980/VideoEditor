import { describe, expect, it } from "vitest";
import { progressCounter } from "../lib/progress";

const base = { fraction: 0.5, eta_secs: null, label: "upscaling" };

describe("progress counter", () => {
  it("names parts for AI upscaling", () => {
    expect(progressCounter({ ...base, step: 59, steps: 76, part: 20, parts: 25 })).toBe(", part 20 of 25");
  });
  it("names steps otherwise", () => {
    expect(progressCounter({ ...base, step: 2, steps: 3 })).toBe(" (step 2 of 3)");
  });
  it("shows nothing for a single step", () => {
    expect(progressCounter({ ...base, step: 1, steps: 1 })).toBe("");
    expect(progressCounter(null)).toBe("");
  });
});
