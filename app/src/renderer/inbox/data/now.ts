// The list for somebody who goes to one of its items right now.

import type { Inbox } from "@goober/protocol";
import { readAll, sessionsSettled } from "../../nav/data/workspace.ts";
import { lookAgain, readInbox } from "./inbox.ts";

/**
 * The page shows a session as closed before the engine has it, and what was
 * asked in it is on the list until then. Nobody is to be led to that.
 */
export async function inboxNow(): Promise<Inbox> {
  const known = readInbox();
  const sessions = readAll("sessions");
  const isBehind = known?.items.some(
    ({ about: { session_id: id } }) =>
      id !== null && sessions.get(id)?.state !== "open",
  );
  if (known && !isBehind) return known;
  await sessionsSettled();
  return lookAgain();
}
