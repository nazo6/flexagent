import { describe, expect, it } from "vitest";
import { LatestRequest } from "./latest-request.ts";

describe("LatestRequest", () => {
  it("only keeps the newest token current", () => {
    const requests = new LatestRequest();
    const first = requests.begin();
    expect(first.isCurrent()).toBe(true);

    const second = requests.begin();
    expect(first.isCurrent()).toBe(false);
    expect(second.isCurrent()).toBe(true);
  });

  it("invalidates in-flight tokens on cancel", () => {
    const requests = new LatestRequest();
    const token = requests.begin();
    requests.cancel();
    expect(token.isCurrent()).toBe(false);
  });
});
