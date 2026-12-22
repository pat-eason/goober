import { expect, test, vi } from "vitest";
import {
  BLANK,
  type Draft,
  Drafts,
  isChanged,
  newIn,
  type Shelf,
} from "./drafts.ts";

function shelf(): Shelf & { all: Map<string, string> } {
  const all = new Map<string, string>();
  return {
    all,
    get length() {
      return all.size;
    },
    key: (at) => [...all.keys()][at] ?? null,
    getItem: (key) => all.get(key) ?? null,
    setItem: (key, text) => void all.set(key, text),
    removeItem: (key) => void all.delete(key),
  };
}

const says = (title: string) => ({ ...BLANK, title });
const fresh = (title: string, plan: string | null = "s"): Draft => ({
  words: says(title),
  plan,
});
const edit = (now: string, before: string, plan = "s"): Draft => ({
  words: says(now),
  plan,
  from: { number: 1, revision: 1, words: says(before) },
});

test("a draft is there again for the next page, and gone when it is forgotten", () => {
  const under = shelf();
  const drafts = new Drafts(under);
  drafts.write("p", "t1", edit("New", "Old"));
  drafts.write("p", newIn(null), fresh("Another", null));
  const next = new Drafts(under);
  expect([...next.of("p").keys()]).toEqual(["t1", "new/none"]);
  expect(next.of("p").get("t1")).toEqual(edit("New", "Old"));
  expect(next.of("other").size).toBe(0);
  next.forget("p", "t1");
  next.forget("p", newIn(null));
  expect(under.all.size).toBe(0);
});

test("a map stays the same until something in it changes", () => {
  const drafts = new Drafts(shelf());
  const heard = vi.fn();
  drafts.watch(heard);
  drafts.write("p", "t1", edit("New", "Old"));
  const before = drafts.of("p");
  drafts.write("q", "t2", edit("New", "Old"));
  expect(drafts.of("p")).toBe(before);
  drafts.forget("p", "never");
  expect(heard).toHaveBeenCalledTimes(2);
});

test("what another page has written is there too", () => {
  const under = shelf();
  const [here, there] = [new Drafts(under), new Drafts(under)];
  here.write("p", "t1", edit("New", "Old"));
  expect(there.of("p").size).toBe(0);
  there.changed("goober.draft/s");
  expect(there.of("p").size).toBe(0);
  there.changed("goober.task/p/t1");
  expect(there.of("p").get("t1")).toEqual(edit("New", "Old"));
});

test("only what would be lost counts as not saved", () => {
  expect(isChanged(fresh("  "))).toBe(false);
  expect(isChanged(fresh("Add a table"))).toBe(true);
  expect(isChanged(edit("Same", "Same"))).toBe(false);
  expect(isChanged(edit("", "Same"))).toBe(true);
  const drafts = new Drafts(shelf());
  drafts.write("p", "t1", edit("Same", "Same"));
  expect(drafts.hasUnsaved("s")).toBe(false);
  drafts.write("p", "t2", edit("New", "Old", "other"));
  expect(drafts.hasUnsaved("s")).toBe(false);
  drafts.write("p", newIn("s"), fresh("Add a table"));
  expect(drafts.hasUnsaved("s")).toBe(true);
});

test("a draft follows a task that the user moves", () => {
  const drafts = new Drafts(shelf());
  drafts.write("p", "t1", edit("New", "Old"));
  drafts.follow("p", "t1", "other");
  expect(drafts.of("p").get("t1")).toEqual(edit("New", "Old", "other"));
  expect(drafts.hasUnsaved("s")).toBe(false);
  expect(drafts.hasUnsaved("other")).toBe(true);
  drafts.follow("p", "never", "other");
  expect([...drafts.of("p").keys()]).toEqual(["t1"]);
});

test("a draft goes with what it is about", () => {
  const under = shelf();
  const drafts = new Drafts(under);
  drafts.write("p", "t1", edit("New", "Old"));
  drafts.write("p", newIn("s"), fresh("Another"));
  drafts.write("q", newIn("other"), fresh("One more", "other"));
  drafts.forgetWhere((_id, { plan }) => plan === "s");
  expect([...under.all.keys()]).toEqual(["goober.task/q/new/other"]);
});
