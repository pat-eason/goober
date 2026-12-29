// No test here waits. The time is the test's own, and it goes on when the test says so.

import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { beingAt, LONGEST, Play, secondsOf } from "./play.ts";

const STEPS = [
  { says: "One.", lasts: 1000 },
  { says: "Two.", lasts: 2000 },
  { says: "Three.", lasts: 1500 },
];

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  // A picture that goes on for nobody would be one of these.
  expect(vi.getTimerCount()).toBe(0);
  vi.useRealTimers();
});

/** One that somebody looks at, and each step that they saw. */
function watched(steps = STEPS) {
  const play = new Play(steps);
  const seen: (number | undefined)[] = [];
  const leave = play.watch(() => seen.push(play.shown().at));
  return { play, seen, leave };
}

test("pictures_drawn: it goes through its steps once, and ends by itself", () => {
  const { play, seen } = watched();
  expect(play.shown()).toEqual({
    at: undefined,
    isMoving: false,
    wasSeen: false,
  });
  play.start(true);
  expect(seen).toEqual([0]);
  vi.advanceTimersByTime(999);
  expect(play.shown().at).toBe(0);
  vi.advanceTimersByTime(1);
  expect(play.shown().at).toBe(1);
  vi.advanceTimersByTime(secondsOf(STEPS) * 1000);
  expect(seen).toEqual([0, 1, 2, undefined]);
  expect(play.shown()).toEqual({
    at: undefined,
    isMoving: false,
    wasSeen: true,
  });
  // Nothing comes after the end, however long the page stays open.
  vi.advanceTimersByTime(10 * LONGEST);
  expect(seen).toHaveLength(4);
});

test("pictures_drawn: it can be stopped at each step, and played from the beginning", () => {
  for (const [stopAt] of STEPS.entries()) {
    const { play, seen } = watched();
    play.start(true);
    for (let at = 0; at < stopAt; at++) vi.advanceTimersToNextTimer();
    expect(play.shown().at).toBe(stopAt);
    play.stop();
    // Whoever stopped it has not seen it to its end.
    expect(play.shown()).toEqual({
      at: undefined,
      isMoving: false,
      wasSeen: false,
    });
    expect(vi.getTimerCount()).toBe(0);
    seen.length = 0;
    play.start(true);
    vi.runAllTimers();
    expect(seen).toEqual([0, 1, 2, undefined]);
  }
});

test("pictures_drawn: nothing goes on once the page is left", () => {
  const { play, leave } = watched();
  const second = play.watch(() => {});
  play.start(true);
  leave();
  expect(play.shown().at).toBe(0);
  second();
  expect(vi.getTimerCount()).toBe(0);
  expect(play.shown().at).toBeUndefined();
});

test("pictures_drawn: one moves at a time", () => {
  const first = watched();
  const second = watched();
  first.play.start(true);
  vi.advanceTimersToNextTimer();
  second.play.start(true);
  expect(first.play.shown().at).toBeUndefined();
  expect(second.play.shown().at).toBe(0);
  expect(vi.getTimerCount()).toBe(1);
  // The end of one that is over is not the end of the other.
  first.play.stop();
  expect(second.play.shown().at).toBe(0);
  second.play.stop();
});

test("pictures_still: without motion a step comes only when it is asked for", () => {
  const { play, seen } = watched();
  play.start(false);
  expect(vi.getTimerCount()).toBe(0);
  vi.advanceTimersByTime(10 * LONGEST);
  expect(seen).toEqual([0]);
  for (const _ of STEPS) play.next();
  expect(seen).toEqual([0, 1, 2, undefined]);
  // There is no step after the last one.
  play.next();
  expect(seen).toHaveLength(4);
});

test("a part comes, matters, and steps back, and without a step all of it is lit", () => {
  const during = (from: number, until?: number) =>
    [undefined, 0, 1, 2, 3].map((at) => beingAt(at, from, until));
  expect(during(1)).toEqual(["lit", "before", "now", "past", "past"]);
  expect(during(1, 2)).toEqual(["lit", "before", "now", "now", "past"]);
  expect(during(0, 3)).toEqual(["lit", "now", "now", "now", "now"]);
});
