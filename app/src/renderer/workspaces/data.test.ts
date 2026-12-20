import type { RepositoryDetails } from "@goober/protocol";
import { beforeEach, expect, test, vi } from "vitest";

/** What the engine has stored. */
const stored = { setup_command: "echo first", copy_files: [".env"] };
let recovered: object | { error: object };
const asked: string[] = [];
vi.stubGlobal("window", {
  goober: {
    onStatus() {},
    async invoke(method: string) {
      asked.push(method);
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

test("an attempt that did not begin is none", async () => {
  const project = { id: "p", workspace: { id: "w" } } as Parameters<
    typeof retrySetup
  >[0];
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
