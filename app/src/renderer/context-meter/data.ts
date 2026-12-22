// How full the agents of a line are, for the parts of the screen that show it.
// All of them look at the same answer, so they never say two things.

import type { ContextReading } from "@goober/protocol";
import { useCallback, useSyncExternalStore } from "react";
import type { Line } from "../chat/data/conversation.ts";
import { isFollowing, listen } from "../nav/data/workspace.ts";
import { call } from "../shell/engine.ts";
import { AllReadings, type Known } from "./readings.ts";

/** Lines whose last numbers are there at once when the user comes back. */
const KEPT = 12;

const all = new AllReadings(async ({ session, thread }) => {
  // `subscribed` comes soon, and asks for all of them.
  if (!isFollowing()) throw new Error("not connected");
  const { value } = await call("context.meter", {
    session_id: session,
    ...(thread === undefined ? {} : { thread_id: thread }),
  });
  return value.agents;
}, KEPT);
listen((message) => all.receive(message));

/** Undefined until the engine has answered for the first time. */
export function useReadings({ session, thread }: Line): Known {
  const watch = useCallback(
    (changed: () => void) => all.of({ session, thread }).watch(changed),
    [session, thread],
  );
  return useSyncExternalStore(watch, () => all.of({ session, thread }).known());
}

export const readingOf = (
  known: Known,
  agent: string | null | undefined,
): ContextReading | undefined =>
  known?.find(({ agent_id }) => agent_id === agent);
