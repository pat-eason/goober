// The list for somebody who goes to one of its items right now.

import type { Inbox } from "@goober/protocol";
import { readAll, sessionsSettled } from "../../nav/data/workspace.ts";
import { isInboxFresh, lookAgain, readInbox } from "./inbox.ts";

/**
 * A tab can say that it waits a moment before the list does, because each is
 * asked for by itself. Whoever goes there right away is not to hear that nothing
 * waits.
 *
 * And the page shows a session as closed before the engine has it, and what was
 * asked in it is on the list until then. Nobody is to be led to that.
 */
export async function inboxNow(): Promise<Inbox> {
  const known = readInbox();
  const sessions = readAll("sessions");
  const isBehind = known?.items.some(
    ({ about: { session_id: id } }) =>
      id !== null && sessions.get(id)?.state !== "open",
  );
  if (known && isInboxFresh() && !isBehind) return known;
  await sessionsSettled();
  return lookAgain();
}
