// What the engine says about a Claude plan that is used up, for the sessions that are
// on the screen: until when, and whether the user has said yes to usage credits there.
//
// Only the engine knows of a yes. It is about money, so the page keeps none of its
// own, and shows no answer that something can have changed since. Asking is reading
// from the engine's memory: no program starts, and nothing is sent anywhere.

import type { ClaudePlanUsedUp } from "@goober/protocol";
import { useEffect } from "react";
import { create } from "zustand";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";

/** By session with all of its threads. "" is one that has yet to begin. */
type Told = Readonly<Record<string, ClaudePlanUsedUp>>;
const useTold = create<Told>()(() => ({}));

/** Whoever comes back to the window can find it connected again and a reply done. */
const TOGETHER = 50;

/** How many lines say it, by session. Nobody asks about any other. */
const shown = new Map<string, number>();
const due = new Set<string>();
let turn = 0;
/** The last question of each session. The answer to an older one comes too late. */
const asked = new Map<string, number>();

function put(session: string, answer: ClaudePlanUsedUp | undefined): void {
  const { [session]: _, ...others } = useTold.getState();
  useTold.setState(
    answer === undefined ? others : { ...others, [session]: answer },
    true,
  );
}

async function ask(session: string): Promise<void> {
  turn += 1;
  const mine = turn;
  asked.set(session, mine);
  const answer = await call(
    "claude_plan.used_up",
    session === "" ? {} : { session_id: session },
    // Then nobody knows, and the page says nothing.
  ).catch(() => undefined);
  if (asked.get(session) === mine && shown.has(session)) put(session, answer);
}

/** All that happens in the same moment is one question. */
function askSoon(sessions: Iterable<string>): void {
  const isWaiting = due.size > 0;
  for (const session of sessions) due.add(session);
  if (isWaiting || due.size === 0) return;
  setTimeout(() => {
    const all = [...due];
    due.clear();
    for (const session of all) if (shown.has(session)) void ask(session);
  }, TOGETHER);
}

const askForAll = (): void => askSoon(shown.keys());

/**
 * After these it can be another one, in whichever session they were. The one with a
 * yes comes before the engine has taken it, and one of the others after that.
 */
const REASONS = new Set([
  "burst.continued",
  "burst.waiting",
  "turn.started",
  "message.completed",
  "message.interrupted",
  "session.purged",
]);

listen((message) => {
  if (
    message.push === "subscribed" ||
    (message.push === "event" && REASONS.has(message.kind))
  )
    askForAll();
});

// An engine that ends has forgotten every yes.
window.goober.onStatus(({ state }) => {
  if (state !== "connected") useTold.setState({}, true);
});

/** What is known now. */
export const toldOf = (session: string): ClaudePlanUsedUp | undefined =>
  useTold.getState()[session];

/** From now on a line on the screen says it, until the function is called. */
export function show(session: string): () => void {
  if (shown.size === 0) window.addEventListener("focus", askForAll);
  shown.set(session, (shown.get(session) ?? 0) + 1);
  askSoon([session]);
  return () => {
    const left = (shown.get(session) ?? 1) - 1;
    if (left > 0) return void shown.set(session, left);
    shown.delete(session);
    asked.delete(session);
    put(session, undefined);
    if (shown.size === 0) window.removeEventListener("focus", askForAll);
  };
}

/** Undefined until the engine has said it. Without a session nobody is asked. */
export function useUsedUp(
  session: string | undefined,
): ClaudePlanUsedUp | undefined {
  useEffect(
    () => (session === undefined ? undefined : show(session)),
    [session],
  );
  return useTold((told) => (session === undefined ? undefined : told[session]));
}

/** A time that the engine has named has come. */
export function useAskAgain(
  session: string | undefined,
  isOver: boolean,
): void {
  useEffect(() => {
    if (isOver && session !== undefined) askSoon([session]);
  }, [isOver, session]);
}
