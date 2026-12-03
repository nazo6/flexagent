import { describe, expect, it } from "vitest";
import { hasAnyUnsaved, hasUnsaved, trackUnsaved } from "./unsaved.ts";

describe("unsaved buffer tracking", () => {
  it("evaluates the dirty callback lazily", () => {
    let dirty = false;
    trackUnsaved("test:lazy", () => dirty);
    expect(hasUnsaved("test:lazy")).toBe(false);
    dirty = true;
    expect(hasUnsaved("test:lazy")).toBe(true);
    trackUnsaved("test:lazy", null);
    expect(hasUnsaved("test:lazy")).toBe(false);
  });

  it("reports whether any buffer is dirty", () => {
    expect(hasAnyUnsaved()).toBe(false);
    trackUnsaved("test:one", () => false);
    trackUnsaved("test:two", () => true);
    expect(hasAnyUnsaved()).toBe(true);
    trackUnsaved("test:two", null);
    expect(hasAnyUnsaved()).toBe(false);
    trackUnsaved("test:one", null);
  });

  it("ignores unknown tabs", () => {
    expect(hasUnsaved("test:missing")).toBe(false);
  });
});
