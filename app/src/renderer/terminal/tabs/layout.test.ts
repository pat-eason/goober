import { beforeEach, expect, test, vi } from "vitest";
import {
  arrange,
  EMPTY,
  type Layout,
  layoutOf,
  neighbour,
  setTabs,
  showTab,
  type Tab,
} from "./layout.ts";

const tab = (id: string, kind = "shell"): Tab => ({ kind, id });
const layout = (ids: string, shown: string): Layout => ({
  is: "tabs",
  tabs: [...ids].map((id) => tab(id)),
  shown: `shell/${shown}`,
});
const ids = ({ tabs, shown }: Layout) => [
  tabs.map(({ id }) => id).join(""),
  shown,
];

test("tabs keep their places, and new ones come last", () => {
  const now = arrange(layout("abc", "b"), [tab("d"), ..."cba"].map(asTab));
  expect(ids(now)).toEqual(["abcd", "shell/b"]);
});
const asTab = (each: Tab | string) =>
  typeof each === "string" ? tab(each) : each;

test.each([
  ["in the middle, the next one", "abc", "b", "ac", "shell/c"],
  ["the last, the one before it", "abc", "c", "ab", "shell/b"],
  ["several, the next that is left", "abcd", "b", "ad", "shell/d"],
  ["all but new ones, the first of those", "ab", "a", "xy", "shell/x"],
  ["none, the first", "", "gone", "xy", "shell/x"],
  ["every one", "ab", "a", "", undefined],
])("when the tab on display goes: %s", (_, before, shown, left, next) => {
  const now = arrange(layout(before, shown), [...left].map(asTab));
  expect(ids(now)).toEqual([left, next]);
});

test("tabs of different kinds can have the same id", () => {
  const both = [tab("a"), tab("a", "handoff")];
  const now = arrange({ ...EMPTY, shown: "handoff/a" }, both);
  expect(now.tabs).toEqual(both);
  expect(now.shown).toBe("handoff/a");
});

test("the neighbour of the last one is the first", () => {
  expect(neighbour(layout("abc", "c"), 1)?.id).toBe("a");
  expect(neighbour(layout("abc", "a"), -1)?.id).toBe("c");
  expect(neighbour(layout("a", "a"), 1)?.id).toBe("a");
  expect(neighbour(EMPTY, 1)).toBeUndefined();
});

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => kept.set(key, value),
  });
});

test("a tab can be shown before the page knows of it", () => {
  setTabs("one", [tab("a"), tab("b")]);
  expect(layoutOf("one").shown).toBe("shell/a");
  showTab("one", tab("c"));
  expect(ids(layoutOf("one"))).toEqual(["abc", "shell/c"]);
  setTabs("one", [tab("a"), tab("b"), tab("c")]);
  expect(ids(layoutOf("one"))).toEqual(["abc", "shell/c"]);
  // Other places have tabs of their own.
  setTabs("two", [tab("a")]);
  expect(ids(layoutOf("two"))).toEqual(["a", "shell/a"]);
});

test("what was on display is on display again after the page was loaded", () => {
  sessionStorage.setItem("tabs three", "shell/b");
  setTabs("three", [tab("a"), tab("b")]);
  expect(layoutOf("three").shown).toBe("shell/b");
});
