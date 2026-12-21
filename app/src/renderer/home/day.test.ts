import { describe, expect, test } from "vitest";
import {
  dayOf,
  type Greeting,
  greetingFor,
  type Picture,
  pictureFor,
  timeOf,
} from "./day.ts";

/** On the clock of this Mac, whichever zone it is in. */
const at = (text: string) => new Date(`2026-${text}`);

const words = ([before, after]: Greeting) => `${before}, Robin${after}`;

test("a time of day begins with its first second", () => {
  const found = [
    "04:59:59",
    "05:00:00",
    "11:59:59",
    "12:00:00",
    "16:59:59",
    "17:00:00",
    "20:59:59",
    "21:00:00",
    "00:00:00",
  ].map((time) => timeOf(at(`06-10T${time}`)));
  expect(found).toEqual([
    "night",
    "morning",
    "morning",
    "afternoon",
    "afternoon",
    "evening",
    "evening",
    "night",
    "night",
  ]);
});

describe("a day", () => {
  test("begins at five in the morning", () => {
    expect(dayOf(at("01-01T05:00:00"))).toBe(1);
    expect(dayOf(at("01-02T04:59:59"))).toBe(1);
    expect(dayOf(at("01-02T05:00:00"))).toBe(2);
    // The first hours of a year belong to the last day of the one before.
    expect(dayOf(at("01-01T04:59:59"))).toBe(365);
  });

  test("is one more than the day before, also when the clocks change", () => {
    const days = Array.from({ length: 365 }, (_, day) =>
      dayOf(new Date(2026, 0, 1 + day, 5)),
    );
    expect(days).toEqual(days.map((_, day) => day + 1));
  });

  test("does not end at midnight for what is shown", () => {
    const [late, early] = [at("06-10T23:30:00"), at("06-11T00:30:00")];
    expect(pictureFor(early, "rotate")).toBe(pictureFor(late, "rotate"));
    expect(greetingFor(early)).toBe(greetingFor(late));
  });
});

describe("the picture", () => {
  test("is another scene each day and at each time of day", () => {
    const day = ["05:00:00", "12:00:00", "17:00:00", "21:00:00"];
    const found = (date: string) =>
      day.map((time) => pictureFor(at(`${date}T${time}`), "rotate"));
    expect(found("01-03")).toEqual<Picture[]>([
      "valley-morning",
      "coast-afternoon",
      "lake-evening",
      "valley-night",
    ]);
    expect(found("01-04")).toEqual<Picture[]>([
      "coast-morning",
      "lake-afternoon",
      "valley-evening",
      "coast-night",
    ]);
  });

  test("is of the scene that was chosen, and none when none is wanted", () => {
    expect(pictureFor(at("01-03T12:00:00"), "lake")).toBe("lake-afternoon");
    expect(pictureFor(at("01-04T23:00:00"), "lake")).toBe("lake-night");
    expect(pictureFor(at("01-03T12:00:00"), "none")).toBeUndefined();
  });
});

describe("the greeting", () => {
  test("is another one each day", () => {
    const morning = (day: number) =>
      words(greetingFor(at(`01-0${day}T08:00:00`)));
    expect([3, 4, 5, 6].map(morning)).toEqual([
      "Morning, Robin. Where should we start?",
      "Good morning, Robin. What has your attention today?",
      "Good morning, Robin. What are we working out?",
      "Good morning, Robin. What has your attention today?",
    ]);
  });

  test("does not always come with the same scene", () => {
    const pairs = new Set(
      Array.from({ length: 9 }, (_, day) => {
        const now = new Date(2026, 0, 1 + day, 8);
        return `${pictureFor(now, "rotate")} ${words(greetingFor(now))}`;
      }),
    );
    expect(pairs.size).toBe(9);
  });
});
