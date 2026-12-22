import type { Thread, ThreadStatus } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  canBranch,
  chainOf,
  countOf,
  isOver,
  rowsOf,
  targetOf,
} from "./tree.ts";

/** `a`, `b in a`, or with how it is: `a merged`, `b in a parked`. */
function threads(...all: string[]): Map<string, Thread> {
  const found = new Map<string, Thread>();
  for (const each of all) {
    const [id = "", ...rest] = each.split(" ");
    const parent = rest[0] === "in" ? (rest[1] ?? null) : null;
    const status = (rest[0] === "in" ? rest[2] : rest[0]) ?? "open";
    found.set(id, {
      id,
      session_id: "s",
      parent_thread_id: parent,
      fork_message_id: "m",
      fork_place: 1,
      depth: (found.get(parent ?? "")?.depth ?? 0) + 1,
      title: null,
      first_words: null,
      status: status as ThreadStatus,
      merge_mode: null,
      origin: null,
      created_at: 0,
    });
  }
  return found;
}

const drawn = (all: Map<string, Thread>) =>
  rowsOf(all).map(
    ({ thread, level, number, place, of, goesOn }) =>
      `${"  ".repeat(level - 1)}${thread.id} ${number}: ${place}/${of} ${goesOn.map((on) => (on ? "|" : ".")).join("")}`,
  );

test("a thread is under the one that it branched from, in the order they came", () => {
  const all = threads("a", "b", "c in a", "d", "e in a", "f in c");
  expect(drawn(all)).toEqual([
    "a 1: 1/3 |",
    "  c 3: 1/2 ||",
    "    f 6: 1/1 ||.",
    "  e 5: 2/2 |.",
    "b 2: 2/3 |",
    "d 4: 3/3 .",
  ]);
  expect(rowsOf(new Map())).toEqual([]);
});

test("one whose parent is not known yet is not lost", () => {
  expect(drawn(threads("b in nowhere"))).toEqual(["b 1: 1/1 ."]);
});

test("as deep as they can be, and a circle ends", () => {
  const deep = threads(
    "t1",
    ...Array.from({ length: 15 }, (_, at) => `t${at + 2} in t${at + 1}`),
  );
  expect(rowsOf(deep).at(-1)).toMatchObject({ level: 16, number: 16 });
  expect(chainOf(deep, "t16")).toHaveLength(16);
  expect(canBranch(15)).toBe(true);
  expect(canBranch(16)).toBe(false);
  expect(chainOf(threads("a in b", "b in a"), "a")).toHaveLength(2);
  expect(chainOf(deep, "nobody")).toEqual([]);
});

test("a result goes one step up, past everything that is over", () => {
  const where = (id: string, ...all: string[]) => {
    const { into, over } = targetOf(threads(...all), id);
    return [into?.id, over?.id];
  };
  expect(where("a", "a")).toEqual([undefined, undefined]);
  expect(where("b", "a", "b in a")).toEqual(["a", undefined]);
  // A parked one is not over.
  expect(where("b", "a parked", "b in a")).toEqual(["a", undefined]);
  for (const over of ["merged", "discarded", "handed_off"])
    expect(where("b", `a ${over}`, "b in a")).toEqual([undefined, "a"]);
  expect(where("c", "a", "b in a merged", "c in b")).toEqual(["a", "b"]);
  expect(
    where("d", "a", "b in a discarded", "c in b merged", "d in c"),
  ).toEqual(["a", "c"]);
});

test("the count says how many still go on", () => {
  const all = threads("a", "b parked", "c merged", "d in a", "e discarded");
  expect(countOf(all)).toEqual({ all: 5, open: 2 });
  expect(isOver("parked")).toBe(false);
  expect(isOver("handed_off")).toBe(true);
});
