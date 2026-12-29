// What was sent from the plan of a session to a coding tool that was open already: what
// waits for it, what came back, and what it has got. The engine knows all of it, so every
// window says the same, and says it again after a restart.

import type { HandoffSend, HandoffSends } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { together } from "../../workarea/plan/together.ts";

/** The last one first, without those that the user took back. */
export type Sends = readonly HandoffSend[];

/** Many events come with one send. */
const TOGETHER_MS = 30;

/** From the engine itself. */
export const readSends = async (session: string): Promise<Sends> =>
  (await call("handoff.sends", { id: session })).value.items;

const isPurge = (message: Delivery): boolean =>
  message.push === "event" && message.kind.endsWith(".purged");

/** Whether this can be about something that was said before of these. */
export function canChange(
  known: Sends | undefined,
  message: Delivery,
): boolean {
  if (message.push !== "event") return false;
  const { kind } = message;
  if (kind.startsWith("review_send.") || isPurge(message)) return true;
  // Whether the plan is another one by now is told only of what waits.
  return (
    /^(task|decision|document)\./.test(kind) && waitingIn(known) !== undefined
  );
}

const all = new Map<string, Asked<HandoffSends | undefined>>();

function sendsOf(session: string): Asked<HandoffSends | undefined> {
  const known = all.get(session);
  if (known) return known;
  const made: Asked<HandoffSends | undefined> = new Asked<
    HandoffSends | undefined
  >(
    async () => ({ items: [...(await readSends(session))] }),
    (message) => canChange(made.now()?.items, message),
    TOGETHER_MS,
  );
  all.set(session, made);
  return made;
}

// What waits has its text with it, and no copy of one that was deleted for good stays.
listen((message) => {
  if (isPurge(message)) for (const asked of all.values()) asked.put(undefined);
});

/** What came with the answer to the click. */
export function putSend(session: string, sent: HandoffSend): void {
  const asked = sendsOf(session);
  const known = asked.now()?.items ?? [];
  const others = known.filter(({ send }) => send.id !== sent.send.id);
  asked.put({ items: [sent, ...others] });
}

/** Undefined for what nobody has looked at yet. */
export const knownSends = (session: string): Sends | undefined =>
  sendsOf(session).now()?.items;

/** Undefined until it is known. */
export function useSends(session: string): Sends | undefined {
  const { watch, now } = sendsOf(session);
  return useSyncExternalStore(watch, now)?.items;
}

/** Of several sessions, in their order. */
export function useAllSends(
  sessions: readonly string[],
): readonly HandoffSends[] | undefined {
  const key = sessions.join(" ");
  const { watch, now } = useMemo(
    () => together(key === "" ? [] : key.split(" ").map(sendsOf)),
    [key],
  );
  return useSyncExternalStore(watch, now);
}

/** One at a time waits from the plan of a session. */
export const waitingIn = (sends: Sends | undefined): HandoffSend | undefined =>
  sends?.find(({ send }) => send.state === "queued");

/**
 * What came back, as long as the user has done nothing about it. `waits` is what the
 * text that is kept here went with.
 */
export const returnedIn = (
  sends: Sends | undefined,
  waits: string | undefined,
): HandoffSend | undefined =>
  sends?.find(
    ({ send }) => send.id === waits && send.state === "returned_to_draft",
  );
