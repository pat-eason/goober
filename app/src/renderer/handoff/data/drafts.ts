// The texts that agents write in this window, one for each session, and when to ask
// again what one would cost. See draft.ts.

import type { HandoffDrafting } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { isPageThere, page } from "../../chat/data/talk.ts";
import { plainName } from "../../identifiers/names.tsx";
import { listen, readAll, sessionsSettled } from "../../nav/data/workspace.ts";
import { placeOf } from "../../nav/places.ts";
import { toast } from "../../settings/parts/messages.ts";
import { call } from "../../shell/engine.ts";
import { showView } from "../../workarea/plan/view.ts";
import { costOf, DRAFT } from "../words.ts";
import { Draft, type DraftState, type Told } from "./draft.ts";
import { briefs, handoffOf, isSeen } from "./handoffs.ts";

const all = new Map<string, Draft>();

/** A build has the text, or is about to get it. */
const FIXED: ReadonlySet<string> = new Set(["starting", "lost", "started"]);

export function draftOf(session: string): Draft {
  const known = all.get(session);
  if (known) return known;
  const made = new Draft(
    session,
    {
      // Not before the engine knows that the session is open.
      price: async (at) => {
        await sessionsSettled();
        return call("handoff.draft_price", at);
      },
      draft: (yes) => call("handoff.draft", yes),
      stop: (draft_id) => call("handoff.draft_stop", { draft_id }),
      codeOf: (error) =>
        (error as { code?: string } | undefined)?.code ?? "internal",
      page,
      isThere: isPageThere,
      isSeen: () => isSeen(session),
      isFixed: () => FIXED.has(handoffOf(session).state().stage.is),
      tell: (told) => tell(session, told),
    },
    briefs,
  );
  all.set(session, made);
  return made;
}

export const useDraftState = (session: string): DraftState => {
  const { watch, state } = draftOf(session);
  return useSyncExternalStore(watch, state);
};

function tell(session: string, told: Told): void {
  const name = plainName(readAll("agents").get(told.agent)?.name, "An agent");
  if (told.is === "dropped") {
    toast({ text: DRAFT.dropped(name, costOf(told.cost)) });
    return;
  }
  const isThere = told.is === "written";
  toast({
    text: isThere ? DRAFT.isThere(name) : DRAFT.isWithout(name),
    link: {
      label: isThere ? DRAFT.show : DRAFT.why,
      href: placeOf.plan(session),
      // The plan can be on its page, or on another one.
      go: () => showView(session, "handoff"),
    },
  });
}

/** Several events come at once. */
const TOGETHER = 250;
let looking: ReturnType<typeof setTimeout> | undefined;

/** What it is made from, who could write it, or what that costs. */
const COUNTS = /^(message|burst|turn|thread|session|agent|price|setting)\./;

function lookSoon(): void {
  if (looking !== undefined) return;
  looking = setTimeout(() => {
    looking = undefined;
    for (const [session, draft] of all) if (isSeen(session)) void draft.look();
  }, TOGETHER);
}

listen((message) => {
  if (message.push === "subscribed") {
    for (const draft of all.values()) draft.connected();
    return;
  }
  if (message.push === "live") {
    if (message.kind !== "handoff.drafting") return;
    const drafting = message.payload as unknown as HandoffDrafting;
    all.get(drafting.session_id)?.heard(drafting);
    return;
  }
  if (message.push !== "event") return;
  const { kind, entity_id: id } = message;
  if (kind === "session.purged") all.delete(id);
  // One comes for each part of a reply.
  if (COUNTS.test(kind) && kind !== "message.part_saved") lookSoon();
});

/** Nobody tells while the window is behind others. */
document.addEventListener("visibilitychange", lookSoon);

window.addEventListener("pagehide", () => {
  for (const draft of all.values()) draft.close();
});
