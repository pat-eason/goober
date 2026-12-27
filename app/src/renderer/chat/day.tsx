// Between two days of a conversation. Beside a message there is only the time.

const DAY = new Intl.DateTimeFormat("en", {
  weekday: "long",
  month: "long",
  day: "numeric",
});
const WITH_YEAR = new Intl.DateTimeFormat("en", { dateStyle: "long" });
const RELATIVE = new Intl.RelativeTimeFormat("en", { numeric: "auto" });

const capital = (words: string): string =>
  words.charAt(0).toUpperCase() + words.slice(1);

/** The day of the calendar here, counted from any one of them. */
function dayOf(time: number): number {
  const date = new Date(time);
  return (
    Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000
  );
}

/** "Today", "Yesterday", and which day it was for all before that. */
export function nameOfDay(time: number, now: number): string {
  const ago = dayOf(now) - dayOf(time);
  if (ago === 0 || ago === 1) return capital(RELATIVE.format(-ago, "day"));
  const isThisYear =
    new Date(time).getFullYear() === new Date(now).getFullYear();
  return (isThisYear ? DAY : WITH_YEAR).format(time);
}

/**
 * `after` is when the message before was written: undefined when there is none,
 * and null while that isn't known. A conversation that began today needs no line
 * that says so.
 */
export function begins(
  time: number,
  after: number | null | undefined,
  now: number,
): boolean {
  if (after === null) return false;
  return dayOf(after ?? now) !== dayOf(time);
}

export function Day({
  of,
  after,
}: {
  of: number;
  after: number | null | undefined;
}) {
  const now = Date.now();
  if (!begins(of, after, now)) return null;
  return (
    <p className="day">
      <span>{nameOfDay(of, now)}</span>
    </p>
  );
}
