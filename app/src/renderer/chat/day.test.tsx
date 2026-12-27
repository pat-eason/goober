import { expect, test } from "vitest";
import { begins, nameOfDay } from "./day.tsx";
import { nameOfTime } from "./thinking.tsx";

const at = (...parts: [number, number, number, number?, number?]): number =>
  new Date(...parts).getTime();
const NOW = at(2026, 2, 3, 9, 30);

test("a day has the name that people use for it", () => {
  expect(nameOfDay(at(2026, 2, 3, 0, 1), NOW)).toBe("Today");
  expect(nameOfDay(at(2026, 2, 2, 23, 59), NOW)).toBe("Yesterday");
  expect(nameOfDay(at(2026, 2, 1), NOW)).toBe("Sunday, March 1");
  expect(nameOfDay(at(2025, 11, 31), NOW)).toBe("December 31, 2025");
});

test("a day begins with its first message, and today needs no line of its own", () => {
  const today = at(2026, 2, 3, 8);
  const before = at(2026, 2, 2, 23, 59);
  expect(begins(today, before, NOW)).toBe(true);
  expect(begins(today, at(2026, 2, 3, 0, 1), NOW)).toBe(false);
  // The first message of all.
  expect(begins(today, undefined, NOW)).toBe(false);
  expect(begins(before, undefined, NOW)).toBe(true);
  // What is before it isn't here yet.
  expect(begins(before, null, NOW)).toBe(false);
});

test("a time is as short as it can be", () => {
  expect(nameOfTime(7)).toBe("7 s");
  expect(nameOfTime(59)).toBe("59 s");
  expect(nameOfTime(125)).toBe("2 min 5 s");
});
