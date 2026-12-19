import { afterEach, describe, expect, it } from "vitest";
import type { WorkbenchCommand } from "./commands.svelte.ts";
import { commandRegistry } from "./commands.svelte.ts";

function command(id: string): WorkbenchCommand {
  return { id, title: id, run: () => undefined };
}

describe("command registry", () => {
  afterEach(() => {
    commandRegistry.unregister("test:a");
    commandRegistry.unregister("test:b");
  });

  it("merges commands from every owner", () => {
    commandRegistry.register("test:a", [command("alpha")]);
    commandRegistry.register("test:b", [command("beta")]);
    expect(commandRegistry.commands.map((entry) => entry.id)).toEqual(["alpha", "beta"]);
  });

  it("replaces an owner's list instead of appending", () => {
    commandRegistry.register("test:a", [command("alpha")]);
    commandRegistry.register("test:a", [command("gamma")]);
    expect(commandRegistry.commands.map((entry) => entry.id)).toEqual(["gamma"]);
  });

  it("removes only the unregistered owner", () => {
    commandRegistry.register("test:a", [command("alpha")]);
    commandRegistry.register("test:b", [command("beta")]);
    commandRegistry.unregister("test:a");
    expect(commandRegistry.commands.map((entry) => entry.id)).toEqual(["beta"]);
  });
});
