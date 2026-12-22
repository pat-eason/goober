// What a closed and an open item both begin with: whether it waits, and since
// when.

import type { InboxItem, InboxKind } from "@goober/protocol";
import { useEffect, useState } from "react";
import { ago } from "../home/when.ts";
import { waiting } from "./words.ts";

/** Nobody waits for these. They are good to know, so they are not amber. */
const QUIET: ReadonlySet<InboxKind> = new Set([
  "tasks_suggested",
  "run_failed",
  "run_cut_off",
  "run_finished",
]);

export const isQuiet = ({ kind }: InboxItem): boolean => QUIET.has(kind);

/** Beside the words that say the same. */
export const State = ({
  item,
  isOver,
}: {
  item: InboxItem;
  isOver: boolean;
}) => (
  <span
    className="waiting-state"
    data-waiting={isOver || isQuiet(item) ? undefined : ""}
    data-over={isOver || undefined}
    aria-hidden="true"
  />
);

/** Beside the number of them. Amber as soon as somebody waits for one of them. */
export const StateOfAll = ({ of }: { of: readonly InboxItem[] }) => (
  <span
    className="waiting-state"
    data-waiting={of.every(isQuiet) ? undefined : ""}
    aria-hidden="true"
  />
);

/** How often "6 min" is looked at again. */
const A_WHILE = 30_000;

export function useTime(): number {
  const [time, setTime] = useState(() => Date.now());
  useEffect(() => {
    const again = () => setTime(Date.now());
    const timer = setInterval(again, A_WHILE);
    // A window that was hidden for long is behind.
    window.addEventListener("focus", again);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", again);
    };
  }, []);
  return time;
}

const full = new Intl.DateTimeFormat("en", {
  dateStyle: "full",
  timeStyle: "short",
});

export const Since = ({ since, time }: { since: number; time: number }) => (
  <time
    className="code soft"
    dateTime={new Date(since).toISOString()}
    title={full.format(since)}
  >
    <span aria-hidden="true">{ago(since, time)}</span>
    <span className="unseen">, {waiting(since, time)}</span>
  </time>
);
