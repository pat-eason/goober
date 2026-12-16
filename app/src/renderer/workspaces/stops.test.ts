import type { WorkspaceState } from "@goober/protocol";
import { expect, test } from "vitest";
import { progressOf } from "./stops.ts";

type Facts = Parameters<typeof progressOf>[1];
const of = (state: WorkspaceState, facts: Partial<Facts> = {}) => {
  const all = { files: true, runs: true, printed: false, failure: undefined };
  const at = progressOf(state, { ...all, ...facts });
  return at && [at.folder, at.files, at.command].join(" ");
};

test("while it runs, it never says more than the engine does", () => {
  expect(of("creating")).toBe("now later later");
  // Copying, or a command that is quiet. Nobody can tell the two apart.
  expect(of("setup_running")).toBe("done now now");
  expect(of("setup_running", { printed: true })).toBe("done done now");
  expect(of("setup_running", { files: false })).toBe("done done now");
  expect(of("setup_running", { runs: false })).toBe("done now left out");
  expect(of("ready")).toBe("done done done");
  expect(of("ready", { runs: false })).toBe("done done left out");
});

test("a failure is at the stop that its reason is about, or at none", () => {
  const at = (failure: string, printed = false) =>
    of("setup_failed", { failure, printed });
  expect(at("setup_command_failed")).toBe("done done halted");
  expect(at("setup_cancelled")).toBe("done done halted");
  expect(at("copy_not_found")).toBe("done halted later");
  expect(at("workspace_incomplete")).toBe("halted later later");
  expect(at("engine_stopped")).toBeUndefined();
  expect(at("engine_stopped", true)).toBe("done done halted");
  expect(at("git_timed_out")).toBeUndefined();
  expect(at("something_new")).toBeUndefined();
});
