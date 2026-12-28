import type { WorkChanges } from "@goober/protocol";
import { expect, test } from "vitest";
import { agedWords, changeWords, files } from "./words.ts";

const MINUTE = 60_000;
const read = (change: object): WorkChanges => ({
  state: "read",
  branch: "goober/gift-cards",
  files: 2,
  added: 12,
  removed: 1,
  uncommitted: 0,
  is_all: true,
  read_at: 0,
  ...change,
});
type Of = Parameters<typeof changeWords>[1];
const at = (state: string, kind = "worktree"): Of =>
  ({ workspace: { state, kind } }) as Of;
const said = (changes: WorkChanges, of = at("ready")) =>
  changeWords(changes, of).said;

test("what has changed is said with what is not committed of it", () => {
  expect(said(read({}))).toBe(
    "2 files changed since the work began. 12 lines added, 1 removed. All of it is committed.",
  );
  expect(said(read({ files: 1, added: 1, removed: 0, uncommitted: 1 }))).toBe(
    "1 file changed since the work began. 1 line added, 0 removed. 1 file not committed.",
  );
  // In a folder of the user's own nobody knows when the work began.
  expect(said(read({ uncommitted: 2 }), at("ready", "folder"))).toBe(
    "2 files changed since the last commit. 12 lines added, 1 removed.",
  );
  expect(said(read({ files: 0 }))).toBe(
    "Nothing has changed since the work began.",
  );
  expect(files(1000, false)).toBe("1,000 files or more");
});

test("what nobody has read is no zero", () => {
  const word = (changes: WorkChanges, state = "ready") =>
    changeWords(changes, at(state)).word;
  expect(word({ state: "not_read" })).toBe("Not checked yet");
  expect(word({ state: "unknown", code: "diff_unavailable" })).toBe(
    "Not in git",
  );
  expect(word({ state: "unknown", code: "git_failed" })).toBe(
    "Changes unknown",
  );
  expect(word(read({ files: 0 }))).toBe("No changes");
  expect(word(read({}))).toBeUndefined();
  // Numbers from before the folder went away say nothing about now.
  expect(word(read({}), "missing")).toBe("Folder missing");
  // One that was never there isn't missing.
  expect(changeWords({ state: "not_read" }, at("missing"), true).word).toBe(
    "Folder not made",
  );
  expect(word(read({}), "trashed")).toBe("Moved to the Trash");
});

test("the time of a look is only said once it is a while ago", () => {
  const now = 100 * MINUTE;
  expect(agedWords(now - MINUTE, now)).toBeUndefined();
  expect(agedWords(now - 2 * MINUTE, now)).toBe("2 min ago");
  expect(agedWords(now - 47 * MINUTE, now)).toBe("47 min ago");
});
