import type { InboxKind } from "@goober/protocol";
import { expect, test } from "vitest";
import { nameOf } from "../../renderer/tools/names.ts";
import { News, switchOf, wordsFor } from "./notices.ts";
import type { Waiting } from "./watch.ts";

const TITLE = `${nameOf("claude")} waits for your answer`;

const item = (id: string, more: Partial<Waiting> = {}): Waiting => ({
  id,
  version: "1",
  kind: "run_asks",
  title: TITLE,
  project: "checkout",
  session: "Payment step",
  ...more,
});
const take = (news: News, ...items: Waiting[]) =>
  news.take({ open: items.length, items }).map(({ id }) => id);

test("only what comes later is news, and each only once", () => {
  const news = new News();
  expect(take(news, item("a"))).toEqual([]);
  expect(take(news, item("a"), item("b"))).toEqual(["b"]);
  expect(take(news, item("b"), item("a"))).toEqual([]);
  // It was answered, and the same run asks again.
  expect(take(news, item("a"))).toEqual([]);
  expect(take(news, item("a"), item("b"))).toEqual(["b"]);
});

test("another question of the same run is news, and one more suggestion isn't", () => {
  const news = new News();
  const kinds: InboxKind[] = ["run_asks", "burst_asks", "tasks_suggested"];
  const all = (version: string) =>
    kinds.map((kind) => item(kind, { kind, version }));
  take(news, ...all("1"));
  expect(take(news, ...all("2"))).toEqual(["run_asks", "burst_asks"]);
});

test("each kind has a switch, and one that isn't known here needs the user", () => {
  expect(switchOf("run_finished")).toBe("notify.done");
  expect(switchOf("day_limit")).toBe("notify.limit");
  expect(switchOf("run_failed")).toBe("notify.need");
  expect(switchOf("from_the_future" as InboxKind)).toBe("notify.need");
});

test("it says which project and which session, and each name once", () => {
  expect(wordsFor([item("a")])).toEqual({
    title: TITLE,
    body: "checkout, Payment step",
  });
  expect(wordsFor([item("a", { session: "checkout" })]).body).toBe("checkout");
  expect(wordsFor([item("a", { session: null })]).body).toBe("checkout");
  expect(wordsFor([item("a", { project: null, session: null })]).body).toBe("");
  const long = wordsFor([item("a", { project: "x\n".repeat(80) })]).body;
  expect(long).toMatch(/^x x .*…, Payment step$/);
  expect([...(long.split(",")[0] ?? "")]).toHaveLength(60);
});

test("several are counted, with the projects that they are in", () => {
  const of = (...projects: string[]) =>
    wordsFor(projects.map((project, at) => item(`${at}`, { project })));
  expect(of("a", "a", "b")).toEqual({
    title: "3 things wait for you",
    body: "a, b",
  });
  expect(of("a", "b", "c", "d", "e").body).toBe("a, b, c and 2 more");
});
