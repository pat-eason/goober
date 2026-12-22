import { expect, test } from "vitest";
import { above, placeOfMove, wrongWay } from "./order.ts";

const task = (number: number, ...after: number[]) => ({
  id: `t${number}`,
  number,
  after: after.map((it) => `t${it}`),
});

/** Of this plan are 1, 3 and 5. The others are elsewhere, in between. */
const all = [1, 2, 3, 4, 5, 6].map((number) => task(number));
const shown = [1, 3, 5].map((number) => task(number));

test("a move goes before the next one that is shown", () => {
  expect(placeOfMove(all, shown, "t5", 0)).toBe("t1");
  expect(placeOfMove(all, shown, "t5", 1)).toBe("t3");
  expect(placeOfMove(all, shown, "t1", 1)).toBe("t5");
});

test("the end is after the last one that is shown, and not after all others", () => {
  expect(placeOfMove(all, shown, "t1", 2)).toBe("t6");
  expect(placeOfMove(shown, shown, "t1", 2)).toBeNull();
  expect(placeOfMove(shown, shown, "t1", 99)).toBeNull();
});

test("what stays where it is needs no command", () => {
  expect(placeOfMove(all, shown, "t1", 0)).toBeUndefined();
  expect(placeOfMove(all, shown, "t1", -1)).toBeUndefined();
  expect(placeOfMove(all, shown, "t5", 3)).toBeUndefined();
  expect(placeOfMove(all, [task(1)], "t1", 1)).toBeUndefined();
  // It is in another plan by now.
  expect(placeOfMove(all, shown, "t2", 0)).toBeUndefined();
});

test("what comes after another can't stand before it", () => {
  const list = [task(1), task(2), task(3, 1), task(4)];
  expect(wrongWay(list, "t3", "t1")).toEqual({ later: 3, earlier: 1 });
  expect(wrongWay(list, "t3", "t2")).toBeUndefined();
  // The other way round it is said the same.
  expect(wrongWay(list, "t1", "t4")).toEqual({ later: 3, earlier: 1 });
  expect(wrongWay(list, "t1", null)).toEqual({ later: 3, earlier: 1 });
  expect(wrongWay(list, "t1", "t3")).toBeUndefined();
  expect(wrongWay(list, "gone", null)).toBeUndefined();
});

test("a task can only come after what stands above it", () => {
  expect(above(shown, "t5").map(({ number }) => number)).toEqual([1, 3]);
  expect(above(shown, "t1")).toEqual([]);
  expect(above(shown, "gone")).toEqual([]);
});
