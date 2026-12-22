// How long ago something was, in as few letters as say it.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
/** So long, what was before midnight still belongs to the same evening. */
const SAME_EVENING = 5 * HOUR;

const weekday = new Intl.DateTimeFormat("en", { weekday: "long" });
const date = new Intl.DateTimeFormat("en", { month: "short", day: "numeric" });
const withYear = new Intl.DateTimeFormat("en", { dateStyle: "medium" });

/** The number of the day that this is on here. */
export const dayOf = (time: number): number => {
  const now = new Date(time);
  return Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / 864e5;
};

export function ago(then: number, now: number): string {
  // The clock of the Mac can have been set back since.
  const passed = Math.max(0, now - then);
  if (passed < MINUTE) return "now";
  if (passed < HOUR) return `${Math.floor(passed / MINUTE)} min`;
  const days = dayOf(now) - dayOf(then);
  if (days === 0 || passed < SAME_EVENING)
    return `${Math.floor(passed / HOUR)} h`;
  return onDay(then, now);
}

/** The day alone, as the end of a sentence: "began yesterday". */
export function onDay(then: number, now: number): string {
  const days = dayOf(now) - dayOf(then);
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 7) return weekday.format(then);
  const sameYear = new Date(then).getFullYear() === new Date(now).getFullYear();
  return (sameYear ? date : withYear).format(then);
}
