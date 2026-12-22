// What a closed and an open item both begin with: whether it waits, and since
// when.

import type { InboxItem, InboxKind } from "@goober/protocol";
import { ago } from "../home/when.ts";
import { waiting } from "./words.ts";

/** Nobody waits for these. They are good to know, so they are not amber. */
const QUIET: ReadonlySet<InboxKind> = new Set([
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
