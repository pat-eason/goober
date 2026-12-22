import { INBOX_LIMITS } from "@goober/protocol";
import { expect, test } from "vitest";
import { backAt, choicesFor } from "./later.ts";

/** In the time of this computer, as somebody who uses it reads a clock. */
const at = (day: number, hour: number, minute = 0): number =>
  new Date(2026, 5, day, hour, minute).getTime();

const untilOf = (now: number) =>
  Object.fromEntries(
    choicesFor("time_or_change", now).map(({ id, until }) => [id, until]),
  );

test("an hour, the next morning, a week, and until it changes", () => {
  expect(untilOf(at(9, 15, 8))).toEqual({
    hour: at(9, 16, 8),
    morning: at(10, 9),
    week: at(16, 9),
    change: null,
  });
});

test("only what can change by itself can wait for that", () => {
  const ids = choicesFor("time", at(9, 15)).map(({ id }) => id);
  expect(ids).toEqual(["hour", "morning", "week"]);
});

test("whoever is still up means the morning that comes next", () => {
  const [, late] = choicesFor("time", at(10, 1, 30));
  expect(late).toMatchObject({ name: "This morning", until: at(10, 9) });
  const [, evening] = choicesFor("time", at(9, 23, 30));
  expect(evening).toMatchObject({
    name: "Tomorrow morning",
    until: at(10, 9),
  });
});

test("nothing is over already, and nothing is too far for the engine", () => {
  const longest = INBOX_LIMITS.laterDays * 24 * 3_600_000;
  for (let hour = 0; hour < 24; hour++)
    for (const minute of [0, 1, 59]) {
      const now = at(9, hour, minute);
      for (const { until } of choicesFor("time", now)) {
        expect(until).toBeGreaterThan(now);
        expect((until as number) - now).toBeLessThanOrEqual(longest);
      }
    }
});

test("it says when it is back as one would say it", () => {
  const now = at(9, 15, 8);
  const said = (until: number | null) =>
    backAt(until, now).replaceAll("\u202f", " ");
  expect(said(null)).toBe("Back when it changes");
  expect(said(at(9, 16, 8))).toBe("Back at 4:08 PM");
  expect(said(at(10, 9))).toBe("Back tomorrow at 9:00 AM");
  expect(said(at(12, 9))).toBe("Back on Friday at 9:00 AM");
  // The same day of the week as today.
  expect(said(at(16, 9))).toBe("Back on June 16 at 9:00 AM");
});
