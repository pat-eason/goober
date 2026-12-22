import type { RepositoryDetails } from "@goober/protocol";
import { beforeEach, expect, test, vi } from "vitest";

/** What the engine has stored. */
const stored = { setup_command: "echo first", copy_files: [".env"] };
let recovered: object | { error: object };
const asked: string[] = [];
/** What came with the last request. */
let last: object;
vi.stubGlobal("window", {
  goober: {
    onStatus() {},
    async invoke(method: string, params: object) {
      asked.push(method);
      last = params;
      if (method === "repository.get") {
        const value = { repository: { id: "r" }, ...stored };
        return {
          result: { seq: 1, value: value as unknown as RepositoryDetails },
        };
      }
      return recovered;
    },
  },
});
const { checkSetup, noteAttempt, recoverWorkspace, retrySetup, useAttempts } =
  await import("./data.ts");

beforeEach(() => {
  asked.length = 0;
  noteAttempt("p", undefined);
});

test("nothing runs when it is not what the user has in front of them", async () => {
  const shown = { command: "echo first", files: [".env"] };
  await checkSetup("r", shown);
  for (const other of [
    { command: "echo second", files: [".env"] },
    { command: "echo first ", files: [".env"] },
    { command: "echo first", files: [] },
    { command: "echo first", files: [".env", ".env.local"] },
    { command: "echo first", files: [".env.local"] },
  ])
    await expect(checkSetup("r", other)).rejects.toThrow("Look at it again");
  expect(new Set(asked)).toEqual(new Set(["repository.get"]));
});

const project = { id: "p", workspace: { id: "w" } } as Parameters<
  typeof retrySetup
>[0];

test("another attempt names the command that the user has seen", async () => {
  recovered = { result: {} };
  await retrySetup(project, "run", "c");
  expect(last).toEqual({ id: "w", setup: "run", setup_command_id: "c" });
  await retrySetup(project, "run");
  expect(last).toEqual({ id: "w", setup: "run", setup_command_id: null });
});

test("an attempt that did not begin is none", async () => {
  const attempt = () => useAttempts.getState()["p"];
  recovered = { error: { code: "workspace_busy", message: "" } };
  await expect(retrySetup(project, "skip")).rejects.toThrow();
  expect(attempt()).toBeUndefined();
  recovered = { result: {} };
  await retrySetup(project, "skip");
  expect(attempt()).toBe("skip");

  // A folder that was there is not set up, so nothing has run in it.
  recovered = { result: { outcome: "reattached", branch_moved: false } };
  await recoverWorkspace(project, "run");
  expect(attempt()).toBeUndefined();
  const made = { outcome: "recreated", recovered_lost: [], rescued: null };
  recovered = { result: made };
  await recoverWorkspace(project, "run");
  expect(attempt()).toBe("run");
});
