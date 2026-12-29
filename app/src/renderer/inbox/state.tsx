// What a closed and an open item both begin with: whether it waits, and since
// when.

import type { InboxItem } from "@goober/protocol";
import { useEffect, useState } from "react";
import { ago } from "../home/when.ts";
import { isQuiet, waiting } from "./words.ts";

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

/** Amber when somebody waits, and an empty ring when nobody does. */
export const Dot = ({
  isWaiting,
  isNew = false,
}: {
  isWaiting: boolean;
  /** It came while the user was here. */
  isNew?: boolean;
}) => (
  <span
    className="waiting-state"
    data-new={isNew || undefined}
    data-waiting={isWaiting ? "" : undefined}
    aria-hidden="true"
  />
);

/** Beside the number of them. Amber as soon as somebody waits for one of them. */
export const StateOfAll = ({ of }: { of: readonly InboxItem[] }) => (
  <Dot isWaiting={!of.every(isQuiet)} />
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
