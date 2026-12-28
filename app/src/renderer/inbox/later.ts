// Until when something can be put off, and how that is said. The times are those
// of a person: an hour, the next morning, a week. A week is the longest that the
// engine takes.

import { INBOX_LIMITS, type InboxWait } from "@goober/protocol";
import { dayOf } from "../home/when.ts";

const HOUR = 3_600_000;
/** When a morning begins. */
const MORNING = 9;
/** Who is still up at this hour means the morning that is about to come. */
const NIGHT_ENDS = 5;

const clock = new Intl.DateTimeFormat("en", { timeStyle: "short" });
const weekday = new Intl.DateTimeFormat("en", { weekday: "long" });
const date = new Intl.DateTimeFormat("en", { month: "long", day: "numeric" });

export interface Choice {
  id: "hour" | "morning" | "week" | "change";
  name: string;
  /** When that is. */
  aside: string;
  /** Null for until it changes. */
  until: number | null;
}

/** At nine in the morning, so many days after `now`. */
function morning(now: number, days: number): number {
  const day = new Date(now);
  return new Date(
    day.getFullYear(),
    day.getMonth(),
    day.getDate() + days,
    MORNING,
  ).getTime();
}

/** The choices for an item that can wait like this. */
export function choicesFor(wait: InboxWait, now: number): readonly Choice[] {
  const isNight = new Date(now).getHours() < NIGHT_ENDS;
  const hour = now + HOUR;
  const next = morning(now, isNight ? 0 : 1);
  // Early in the morning nine o'clock in a week would be more than a week.
  const longest = now + INBOX_LIMITS.laterDays * 24 * HOUR;
  const week = Math.min(morning(now, INBOX_LIMITS.laterDays), longest);
  const choices: Choice[] = [
    { id: "hour", name: "In an hour", aside: clock.format(hour), until: hour },
    {
      id: "morning",
      name: isNight ? "This morning" : "Tomorrow morning",
      aside: clock.format(next),
      until: next,
    },
    {
      id: "week",
      name: "In a week",
      aside: `${date.format(week)}, ${clock.format(week)}`,
      until: week,
    },
  ];
  if (wait === "time_or_change")
    choices.push({
      id: "change",
      name: "When it changes",
      aside: "No set time",
      until: null,
    });
  return choices;
}

/** "Back tomorrow at 9:00 AM". */
export const backAt = (until: number | null, now: number): string =>
  until === null ? "Back when it changes" : `Back ${comingAt(until, now)}`;

/** "tomorrow at 9:00 AM", for a time that is still to come. */
export function comingAt(then: number, now: number): string {
  const days = dayOf(then) - dayOf(now);
  const time = clock.format(then);
  if (days <= 0) return `at ${time}`;
  if (days === 1) return `tomorrow at ${time}`;
  // In a week it is the same day of the week as today.
  const day = days < 7 ? weekday.format(then) : date.format(then);
  return `on ${day} at ${time}`;
}

/** "until 3:40 PM", or "until tomorrow at 9:00 AM". */
export const untilAt = (then: number, now: number): string =>
  `until ${comingAt(then, now).replace(/^(?:at|on) /, "")}`;
