import { expect, test } from "vitest";
import { ago, onDay } from "./when.ts";

/** On the clock of this Mac, whichever zone it is in. A Wednesday. */
const now = new Date("2026-06-10T09:30:00").getTime();
const then = (text: string) => ago(new Date(text).getTime(), now);

test("how long ago is said as short as it can be", () => {
  expect(
    [
      "2026-06-10T09:29:01",
      "2026-06-10T09:29:00",
      "2026-06-10T08:30:01",
      "2026-06-10T08:30:00",
      "2026-06-10T00:10:00",
      "2026-06-09T23:50:00",
      "2026-06-09T09:00:00",
      "2026-06-08T23:00:00",
      "2026-06-04T12:00:00",
      "2026-06-03T12:00:00",
      "2025-12-31T12:00:00",
    ].map(then),
  ).toEqual([
    "now",
    "1 min",
    "59 min",
    "1 h",
    "9 h",
    "yesterday",
    "yesterday",
    "Monday",
    "Thursday",
    "Jun 3",
    "Dec 31, 2025",
  ]);
});

test("an evening goes on after midnight", () => {
  const late = new Date("2026-06-11T00:30:00").getTime();
  expect(ago(now + 14 * 3_600_000, late)).toBe("1 h");
  expect(ago(now, late)).toBe("yesterday");
});

test("a clock that was set back makes nothing negative", () => {
  expect(ago(now + 60_000, now)).toBe("now");
  expect(onDay(now + 48 * 3_600_000, now)).toBe("today");
});

test("the day alone has no hours", () => {
  const day = (text: string) => onDay(new Date(text).getTime(), now);
  expect(
    ["2026-06-10T00:10:00", "2026-06-09T23:50:00", "2026-06-08T09:00:00"].map(
      day,
    ),
  ).toEqual(["today", "yesterday", "Monday"]);
  expect(day("2026-06-03T12:00:00")).toBe("Jun 3");
});
