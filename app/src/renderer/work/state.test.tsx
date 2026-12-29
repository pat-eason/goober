import type { CodingRunState, InboxItem, InboxKind } from "@goober/protocol";
import { expect, test } from "vitest";
import { type GoesOn, NOTHING, QUIET_RANK, stateOfWork } from "./state.ts";

const NOW = 60 * 60_000;
const run = (id: string, state: CodingRunState, minutes = 6) => ({
  id,
  tool: "claude" as const,
  state,
  changed_at: NOW - minutes * 60_000,
});
const item = (kind: InboxKind, run_id: string | null = null): InboxItem =>
  ({
    id: `the ${kind}`,
    kind,
    title: `The title of ${kind}`,
    about: { run_id, tool: run_id && "claude" },
  }) as InboxItem;
const state = (goesOn: Partial<GoesOn>) =>
  stateOfWork({ ...NOTHING, ...goesOn }, NOW);

test("what waits for the user comes before what is at work, and that before the rest", () => {
  const waits = state({
    items: [item("decision_open")],
    runs: [run("a", "working")],
  });
  const news = state({
    items: [item("run_finished", "a")],
    runs: [run("a", "done")],
  });
  const works = state({ runs: [run("a", "working")] });
  const writes = state({ writing: "a-session" });
  const rests = state({ runs: [run("a", "idle")] });
  const open = state({ terminals: ["t"] });
  const marks = [waits, news, works, writes, rests, open].map((it) => it?.mark);
  expect(marks).toEqual([
    "waits",
    "news",
    "works",
    "works",
    undefined,
    undefined,
  ]);
  const ranks = [waits, news, works, writes, rests, open].map((it) => it?.rank);
  expect(ranks).toEqual([0, 1, 2, 2, 3, 3]);
  expect(state({})).toBeUndefined();
  expect(Math.max(...ranks.map((it) => it ?? 0))).toBeLessThan(QUIET_RANK);
});

test("a run that waits is named, and leads to its terminal", () => {
  // The list knows of the question before the run has another state.
  const asks = state({
    items: [item("run_asks", "a")],
    runs: [run("a", "working")],
  });
  expect(asks?.words).toBe("Claude Code: asking you something, 6 min");
  expect(asks?.way).toEqual({ kind: "coding_run", id: "a" });
  const failed = state({
    items: [item("run_failed", "a")],
    runs: [run("a", "errored")],
  });
  expect(failed?.words).toBe("Claude Code: stopped by an error, 6 min");
});

test("everything else that waits is answered on the list", () => {
  const one = state({ items: [item("decision_open")] });
  expect(one?.words).toBe("The title of decision_open");
  expect(one?.way).toEqual({ kind: "item", id: "the decision_open" });
  const two = state({
    items: [item("run_asks", "a"), item("decision_open")],
    runs: [run("a", "needs_you")],
  });
  // Work has stopped for the first one, so that is the one to go to.
  expect(two?.words).toBe("The title of run_asks");
  expect(two?.more).toBe("And 1 more");
  expect(two?.way).toEqual({ kind: "coding_run", id: "a" });
  const ended = (kind: InboxKind) => state({ items: [item(kind, "b")] })?.words;
  expect(ended("run_cut_off")).toBe("Claude Code: ended early");
  expect(ended("run_finished")).toBe("Claude Code: finished");
  const quiet = state({
    items: [item("run_finished", "a"), item("run_cut_off", "b")],
  });
  expect(quiet?.words).toBe("Two things are waiting for you");
  expect(quiet?.way).toEqual({ kind: "item", id: "the run_finished" });
});

test("a tool that says what it works on is known by that", () => {
  const titled = { ...run("a", "working"), title: "Round fees" };
  expect(state({ runs: [titled] })).toMatchObject({
    words: "At work, 6 min",
    more: "Round fees",
  });
  expect(
    state({ items: [item("run_asks", "a")], runs: [titled] }),
  ).toMatchObject({ words: "Asking you something, 6 min", more: "Round fees" });
});

test("what waits doesn't hide what is at work", () => {
  const items = [item("run_cut_off", "gone")];
  const [a, b] = [run("a", "working"), run("b", "working")];
  const more = (goesOn: Partial<GoesOn>) => state({ items, ...goesOn })?.more;
  expect(state({ items, runs: [a] })?.words).toBe("Claude Code: ended early");
  expect(more({ runs: [a] })).toBe("At work: Claude Code");
  expect(more({ runs: [{ ...a, title: "Round fees" }] })).toBe(
    "At work: Round fees",
  );
  expect(more({ runs: [a, b, run("c", "idle")] })).toBe("2 at work");
  expect(more({ runs: [run("c", "idle")] })).toBeUndefined();
});

test("of several, the one that is at work is what the line leads to", () => {
  const both = state({ runs: [run("a", "idle"), run("b", "working")] });
  expect(both?.way).toEqual({ kind: "coding_run", id: "b" });
  expect(both?.words.replaceAll("\u00a0", " ")).toMatch(
    /^2 coding tools: 1 at work/,
  );
  expect(state({ terminals: ["t", "u"] })?.words).toBe("2 terminals are open");
});
