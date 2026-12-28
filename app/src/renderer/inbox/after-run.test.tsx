// What the card of a coding tool that is over says about the changes. Where its
// button leads is in e2e/inbox.spec.ts.

import type { InboxItem, WorkChanges } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, expect, test, vi } from "vitest";

const FOLDER = { text: "/work/garden" };
let changes: WorkChanges | undefined;
let folder: { text: string } | "purged" = FOLDER;
let kind = "worktree";

vi.stubGlobal("window", { goober: { onStatus: () => {} } });
vi.stubGlobal("location", { hash: "" });
vi.mock("../search/go.ts", () => ({ openMessage() {} }));
vi.mock("../session/address.ts", () => ({ wayToProgram() {} }));
vi.mock("../work/data.ts", () => ({
  useOverview: () => changes && { items: [{ project_id: "garden", changes }] },
}));
vi.mock(import("../workarea/data/runs.ts"), async (original) => ({
  ...(await original()),
  useRuns: () => new Map([["a-run", { folder }]]) as never,
}));
vi.mock(import("../nav/data/workspace.ts"), async (original) => ({
  ...(await original()),
  useOne: (() => ({ workspace: { kind, path: FOLDER } })) as never,
}));
const { AfterRun, Changed, HowMuch } = await import("./after-run.tsx");

const item = {
  project_id: "garden",
  since: 1_000,
  about: { run_id: "a-run" },
  open: { place: "run", label: "Open terminal" },
} as unknown as InboxItem;
const read = (count: number, more = {}): WorkChanges => ({
  state: "read",
  branch: null,
  files: count,
  added: 12,
  removed: 4,
  uncommitted: 0,
  is_all: true,
  read_at: 2_000,
  ...more,
});
const seen = () => {
  const html = renderToStaticMarkup(
    <>
      <Changed item={item} />
      <AfterRun item={item} />
    </>,
  );
  return {
    says: html.match(/<p class="waiting-changed">.*?<\/p>/)?.[0],
    buttons: [...html.matchAll(/<button[^>]*class="([^"]*)"[^>]*>(.*?)</g)].map(
      ([, look, words]) => `${words}${look?.includes("main") ? " (main)" : ""}`,
    ),
  };
};
const ONLY_TERMINAL = ["Open terminal (main)"];

beforeEach(() => {
  [changes, folder, kind] = [undefined, FOLDER, "worktree"];
});

test("with changes, those are what somebody looks at first", () => {
  changes = read(3);
  const { says, buttons } = seen();
  expect(says?.replaceAll(/<[^>]+>/g, " ")).toMatch(
    /Changed since the work began: +3 files +\+12 +−4/,
  );
  expect(buttons).toEqual(["See changes (main)", "Open terminal"]);
  changes = read(500, { is_all: false });
  expect(seen().says).toContain("500 files or more");
  kind = "folder";
  expect(seen().says).toContain("Changed since the last commit:");
});

test("without one it says so, and there is only the terminal", () => {
  changes = read(0);
  const { says, buttons } = seen();
  expect(says).toContain("Nothing has changed since the work began.");
  expect(buttons).toEqual(ONLY_TERMINAL);
});

test("a look from before it was over doesn't say that nothing has changed", () => {
  changes = read(0, { read_at: 999 });
  expect(seen()).toEqual({ says: undefined, buttons: ONLY_TERMINAL });
  changes = read(2, { read_at: 999 });
  expect(seen().says).toContain("2 files");
});

test("nothing is said of what nobody knows", () => {
  const unknown = { state: "unknown", code: "diff_unavailable" } as const;
  for (const it of [undefined, { state: "not_read" } as const, unknown]) {
    changes = it;
    expect(seen()).toEqual({ says: undefined, buttons: ONLY_TERMINAL });
  }
});

test("a tool that worked somewhere else says nothing about this folder", () => {
  changes = read(3);
  for (const other of [{ text: "/work/garden/docs" }, "purged"] as const) {
    folder = other;
    expect(seen()).toEqual({ says: undefined, buttons: ONLY_TERMINAL });
  }
});

test("in a line there is only how much it is", () => {
  const says = () =>
    renderToStaticMarkup(<HowMuch item={item} />)
      .replaceAll(/<[^>]+>/g, " ")
      .replaceAll(/\s+/g, " ")
      .trim();
  expect(says()).toBe("");
  changes = read(3);
  expect(says()).toMatch(/^3 files \+12 .*4/);
  changes = read(0);
  expect(says()).toBe("No changes");
  changes = read(0, { read_at: 999 });
  expect(says()).toBe("");
});
