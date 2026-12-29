// Everything that waits for the user, as the engine lists it: the number in the
// top bar and the list on Home both read this. The order is the engine's, and
// nothing here sorts.
//
// The engine sends no message for every change, so it is asked again after
// everything that can be one. docs/PROTOCOL.md has the list, in "When to ask
// again".

import type {
  Inbox,
  InboxAnswer,
  InboxItem,
  Versioned,
} from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { call } from "../../shell/engine.ts";

const ABOUT = [
  "burst",
  "coding_run",
  "workspace",
  "project",
  "session",
  "task",
  "decision",
  "repository",
  "thread",
  "agent",
];
const LIVE = ["coding_run.question", "inbox.changed"];
const TOGETHER_MS = 100;
/** The clocks of the engine and of the page can differ by a little. */
const A_LITTLE_LATER = 250;

/** What the user has not been shown, or not like this. Nothing was done. */
const STALE = ["item_stale", "decision_stale", "question_answered"];

/** How often the user has changed something here. */
let changes = 0;

const asked: Asked<Versioned<Inbox>> = new Asked(
  async () => {
    const before = changes;
    const answer = await call("inbox.items", {});
    // Putting something off is no event, so `seq` doesn't tell which is newer.
    const known = before === changes ? undefined : asked.now();
    return newest(known ?? answer);
  },
  (message) => canChange(message),
  TOGETHER_MS,
);

function canChange(message: Delivery): boolean {
  if (message.push === "live") return LIVE.includes(message.kind);
  if (message.push !== "event") return false;
  return (
    ABOUT.includes(message.entity_type) || message.kind === "setting.changed"
  );
}

/** An answer that was under way can be from before what the user just did. */
function newest(answer: Versioned<Inbox>): Versioned<Inbox> {
  const before = asked.now();
  const now = before && before.seq > answer.seq ? before : answer;
  askInTime(now.value);
  const isSame =
    before && JSON.stringify(before.value) === JSON.stringify(now.value);
  // The same object, so that nobody is drawn again for nothing.
  return isSame ? { seq: now.seq, value: before.value } : now;
}

let timer: ReturnType<typeof setTimeout> | undefined;

/** Time makes no event. A request ends by itself, and a day does. */
function askInTime({ items }: Inbox): void {
  clearTimeout(timer);
  const ends = items.flatMap((item) => endOf(item) ?? []);
  if (ends.length === 0) return;
  const next = Math.min(...ends) - Date.now() + A_LITTLE_LATER;
  timer = setTimeout(() => asked.soon(), Math.max(next, A_LITTLE_LATER));
}

function endOf({ kind, detail }: InboxItem): number | undefined {
  if ("request" in detail) return detail.request.expires_at;
  if (kind !== "day_limit" && kind !== "burst_day_limit") return undefined;
  const now = new Date();
  const [year, month, day] = [now.getFullYear(), now.getMonth(), now.getDate()];
  return new Date(year, month, day + 1).getTime();
}

/** For what is no component. */
export const readInbox = (): Inbox | undefined => asked.now()?.value;

/** False from the moment that something came which can have changed it. */
export const isInboxFresh = (): boolean => asked.isFresh();

/** It is asked for as long as somebody watches. */
export const watchInbox = asked.watch;

/** Undefined until it is known. */
export const useInbox = (): Inbox | undefined =>
  useSyncExternalStore(watchInbox, readInbox, readInbox);

/** Ask at once. Resolves to how it is now. */
export async function lookAgain(): Promise<Inbox> {
  const answer = newest(await call("inbox.items", {}));
  asked.put(answer);
  return answer.value;
}

export interface Done {
  /** False when it was not as the user had read it, and nothing was done. */
  isDone: boolean;
  /** How it is since. */
  inbox: Inbox;
}

/**
 * Give one of the answers that the engine has offered for an item. `goesOn` is the
 * agent that replies to a chosen one, which costs money.
 */
export const answerItem = (
  { id, version }: InboxItem,
  answer: InboxAnswer,
  goesOn?: string,
): Promise<Done> =>
  change(
    call("inbox.answer", {
      id,
      version,
      answer,
      ...(goesOn === undefined ? {} : { go_on_with: goesOn }),
    }),
  );

/** Off the list until then, or until it changes. It is under Later meanwhile. */
export const putOff = (
  { id, version }: InboxItem,
  until: number | null,
): Promise<Done> => change(call("inbox.later", { id, version, until }));

/** On the list again. */
export const takeBack = ({ id, version }: InboxItem): Promise<Done> =>
  change(call("inbox.unlater", { id, version }));

/** The coding tools that are over and that nobody has looked at. */
export const isOfRun = ({ detail }: InboxItem): boolean => "run" in detail;

/**
 * Off the list for good, for coding tools that are over: the user says that they
 * don't have to look at them. One that has done more since they read it stays, and
 * `count` is how many were as they had read them.
 */
export async function dismiss(
  items: readonly InboxItem[],
): Promise<{ count: number; inbox: Inbox }> {
  const { items: there } = await lookAgain();
  const same = items.filter(
    (item) =>
      isOfRun(item) &&
      there.some(
        ({ id, version }) => id === item.id && version === item.version,
      ),
  );
  for (const { about } of same)
    if (about.run_id !== null)
      await call("coding_run.seen", { id: about.run_id });
  return { count: same.length, inbox: await lookAgain() };
}

/**
 * All of these go with the version that the user had in front of them. If it is
 * another one by now they get to see that, and nothing is ever sent again from
 * here.
 */
async function change(sent: Promise<Versioned<Inbox>>): Promise<Done> {
  try {
    const answer = await sent;
    changes += 1;
    const done = newest(answer);
    asked.put(done);
    return { isDone: true, inbox: done.value };
  } catch (error) {
    if (!STALE.some((code) => hasCode(error, code))) throw error;
    return { isDone: false, inbox: await lookAgain() };
  }
}
