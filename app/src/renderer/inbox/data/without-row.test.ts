import type { InboxItem } from "@goober/protocol";
import { expect, test } from "vitest";
import { withoutRow } from "./without-row.ts";

const item = (
  id: string,
  kind: InboxItem["kind"],
  detail: string,
  about: object = {},
  project_id: string | null = "checkout",
) =>
  ({
    id,
    kind,
    project_id,
    about: { session_id: null, run_id: null, ...about },
    detail: { [detail]: {} },
  }) as unknown as InboxItem;

const inSession = { session_id: "payment" };
const ITEMS = [
  item("asks", "run_asks", "question", { run_id: "in-a-tab" }),
  item("asks-elsewhere", "run_asks", "question", { run_id: "in-no-tab" }),
  item("held", "burst_asks", "spending", inSession),
  item("setup", "setup_failed", "setup"),
  item("setup-elsewhere", "setup_failed", "setup", {}, "gifts"),
  item("day", "day_limit", "day", {}, null),
  item("decision", "decision_open", "decision", inSession),
  item("decision-of-none", "decision_open", "decision"),
  item("tasks", "tasks_suggested", "tasks", inSession),
  item("finished", "run_finished", "run", { run_id: "over" }),
];
const found = (
  sessions: string[],
  marked: string[],
  project = "checkout",
): string[] =>
  withoutRow(ITEMS, project, new Set(sessions), new Set(marked)).map(
    ({ id }) => id,
  );

test("what has a mark on a row below is not marked again", () => {
  expect(found(["payment"], ["coding_run/in-a-tab"])).toEqual([
    "asks-elsewhere",
    "setup",
    "decision-of-none",
    "tasks",
    "finished",
  ]);
});

test("without a row for its session the project stands for it", () => {
  expect(found([], [])).toEqual([
    "asks",
    "asks-elsewhere",
    "held",
    "setup",
    "decision",
    "decision-of-none",
    "tasks",
    "finished",
  ]);
});

test("each project has its own, and what is of none is on none", () => {
  expect(found([], [], "gifts")).toEqual(["setup-elsewhere"]);
});
