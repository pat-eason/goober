// When a text that waited has gone to its tool, or has turned out to have gone while
// nobody was here. The user has nothing to do for that, so nothing opens and nothing
// moves. Only the page that said that it waits gives its place back to the plan.

import { listen } from "../nav/data/workspace.ts";
import { briefs } from "./data/handoffs.ts";
import { knownSends, readSends, type Sends } from "./data/sends.ts";
import { backToPlan } from "./start.ts";

/** The session, if this is what its text went with. */
function hasGone(session: string, send: string, sends: Sends | undefined) {
  briefs.hasGone(session);
  const run = sends?.find((it) => it.send.id === send)?.run;
  if (run) backToPlan(session, run);
}

async function lookAt(session: string, waits: string): Promise<void> {
  const sends = await readSends(session);
  const it = sends.find(({ send }) => send.id === waits)?.send;
  // It was taken back in another window.
  if (it === undefined) briefs.change(session, { waits: undefined });
  else if (it.state === "sent") hasGone(session, waits, sends);
}

listen((message) => {
  if (message.push === "subscribed") {
    // Without a connection the next one asks again.
    for (const [session, waits] of briefs.waiting())
      lookAt(session, waits).catch(() => undefined);
    return;
  }
  if (message.push !== "event") return;
  const { kind, entity_id: id } = message;
  if (kind !== "review_send.sent" && kind !== "review_send.cancelled") return;
  for (const [session, waits] of briefs.waiting()) {
    if (waits !== id) continue;
    if (kind === "review_send.sent")
      hasGone(session, waits, knownSends(session));
    else briefs.change(session, { waits: undefined });
  }
});
