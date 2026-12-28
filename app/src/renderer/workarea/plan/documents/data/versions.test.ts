import type { PlanDocumentVersion } from "@goober/protocol";
import { expect, test } from "vitest";
import { runsOf } from "./versions.ts";

const MINUTE = 60_000;

/** The oldest first, as they were made. */
const made = (
  ...all: [who: "user" | "agent", minute: number, more?: object][]
): PlanDocumentVersion[] =>
  all
    .map(([kind, minute, more], at) => ({
      version: at + 1,
      title: { text: "Retries" },
      written_by: { kind, agent_id: null, pairing_id: null },
      marks: { read_files: false, read_web: false, outside: false },
      restored_from: null,
      taken: false,
      message_id: null,
      bytes: 10,
      created_at: minute * MINUTE,
      ...more,
    }))
    .toReversed();

const told = (versions: readonly PlanDocumentVersion[]): string[] =>
  runsOf(versions).map(({ last, from }) =>
    last.version === from ? `${from}` : `${from}-${last.version}`,
  );

test("what the user wrote in one go is one change", () => {
  expect(
    told(
      made(
        ["agent", 0],
        ["user", 1],
        ["user", 2],
        ["user", 3],
        ["agent", 4],
        ["user", 5],
      ),
    ),
  ).toEqual(["6", "5", "2-4", "1"]);
});

test("after a long pause it is another one", () => {
  expect(told(made(["user", 0], ["user", 15], ["user", 31]))).toEqual([
    "3",
    "1-2",
  ]);
});

test("what an agent wrote is never put together", () => {
  expect(told(made(["agent", 0], ["agent", 1]))).toEqual(["2", "1"]);
});

test("going back is a change of its own", () => {
  expect(
    told(made(["user", 0], ["user", 1], ["user", 2, { restored_from: 1 }])),
  ).toEqual(["3", "1-2"]);
});
