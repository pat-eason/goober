import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";
import { FolderWatch } from "./watching.ts";

const ID = "w";
const SLOW = { code: "files_timeout" };

let answers: ("on" | object)[];
const engine = {
  watch: vi.fn(async () => {
    const answer = answers.shift() ?? SLOW;
    if (answer !== "on") throw answer;
  }),
  unwatch: vi.fn(async () => {}),
};
const changed = vi.fn();
const viewed = vi.fn();
let folder: FolderWatch;

const live = (kind: string, workspace_id = ID) =>
  folder.receive({ push: "live", kind, payload: { workspace_id } } as Delivery);
const subscribed = () => folder.receive({ push: "subscribed" } as Delivery);
const seconds = (count: number) =>
  vi.advanceTimersByTimeAsync(Math.round(count * 1_000));
/** At which second each try was. */
async function triesIn(count: number): Promise<number[]> {
  const tries: number[] = [];
  let seen = engine.watch.mock.calls.length;
  for (let second = 1; second <= count; second++) {
    await seconds(1);
    if (engine.watch.mock.calls.length > seen) tries.push(second);
    seen = engine.watch.mock.calls.length;
  }
  return tries;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  answers = [];
  folder = new FolderWatch(ID, engine, { changed, viewed });
});
afterEach(() => vi.useRealTimers());

test("a watch that begins at once is told nobody, and looks once more", async () => {
  answers = ["on"];
  folder.start();
  await seconds(60);
  expect(engine.watch).toHaveBeenCalledTimes(1);
  expect(folder.isLate()).toBe(false);
  expect(changed).toHaveBeenCalledTimes(1);
});

test("one that doesn't begin is tried again, less and less often", async () => {
  folder.start();
  await seconds(0);
  expect(engine.watch).toHaveBeenCalledTimes(1);
  expect(await triesIn(121)).toEqual([1, 3, 7, 15, 31, 61, 91, 121]);
  // Nothing came of any of them, so there was no reason to look again.
  expect(changed).not.toHaveBeenCalled();
});

test("nothing is said of it for ten seconds, and then until it works", async () => {
  answers = [SLOW, SLOW, SLOW, SLOW, "on"];
  const told = vi.fn();
  folder.listen(told);
  folder.start();
  await seconds(9.9);
  expect(folder.isLate()).toBe(false);
  await seconds(0.2);
  expect(folder.isLate()).toBe(true);
  expect(changed).not.toHaveBeenCalled();
  await seconds(5);
  expect(folder.isLate()).toBe(false);
  expect(changed).toHaveBeenCalledTimes(1);
  expect(told).toHaveBeenCalledTimes(2);
  await seconds(120);
  expect(engine.watch).toHaveBeenCalledTimes(5);
});

test("the user can try at once, and the pauses go on from there", async () => {
  folder.start();
  await seconds(20);
  const before = engine.watch.mock.calls.length;
  folder.tryNow();
  expect(engine.watch).toHaveBeenCalledTimes(before + 1);
  answers = ["on"];
  folder.tryNow();
  await seconds(0);
  expect(folder.isLate()).toBe(false);
  await seconds(120);
  expect(engine.watch).toHaveBeenCalledTimes(before + 2);
});

test("it hears of its own folder only", async () => {
  answers = ["on"];
  folder.start();
  await seconds(0);
  changed.mockClear();
  live("files.changed", "other");
  live("pr.changed");
  expect(changed).not.toHaveBeenCalled();
  live("files.changed");
  expect(changed).toHaveBeenCalledTimes(1);
});

test("a mark is no change in the folder", async () => {
  answers = ["on"];
  live("files.viewed_changed");
  folder.start();
  await seconds(0);
  changed.mockClear();
  live("files.viewed_changed", "other");
  expect(viewed).not.toHaveBeenCalled();
  live("files.viewed_changed");
  expect(viewed).toHaveBeenCalledTimes(1);
  expect(changed).not.toHaveBeenCalled();
});

test("with another connection it begins again, because that one doesn't know", async () => {
  answers = ["on", "on"];
  folder.start();
  await seconds(0);
  changed.mockClear();
  subscribed();
  // What happened in between isn't known.
  expect(changed).toHaveBeenCalledTimes(1);
  await seconds(0);
  expect(engine.watch).toHaveBeenCalledTimes(2);
  expect(changed).toHaveBeenCalledTimes(2);
});

test("while there is no connection it says nothing of its own", async () => {
  answers = Array.from({ length: 9 }, () => ({ code: "not_connected" }));
  folder.start();
  await seconds(60);
  expect(folder.isLate()).toBe(false);
});

test("one that ended looks what happened, and begins again after a moment", async () => {
  answers = ["on", "on"];
  folder.start();
  await seconds(0);
  changed.mockClear();
  live("files.watch_ended");
  expect(changed).toHaveBeenCalledTimes(1);
  await seconds(0.9);
  expect(engine.watch).toHaveBeenCalledTimes(1);
  await seconds(0.2);
  expect(engine.watch).toHaveBeenCalledTimes(2);
});

test("whoever stops it hears no more of it, whatever is still on its way", async () => {
  let begin: () => void = () => {};
  engine.watch.mockImplementationOnce(
    () => new Promise<void>((resolve) => (begin = resolve)),
  );
  folder.start();
  await folder.stop();
  expect(engine.unwatch).toHaveBeenCalledTimes(1);
  begin();
  live("files.changed");
  subscribed();
  await seconds(120);
  expect(changed).not.toHaveBeenCalled();
  expect(folder.isLate()).toBe(false);
  expect(engine.watch).toHaveBeenCalledTimes(1);
});
