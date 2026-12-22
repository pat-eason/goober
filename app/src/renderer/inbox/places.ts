// Where an item leads: the place that the engine names, as an address. Going
// there is all that happens. Nothing is typed there and nothing is answered.

import type { InboxItem, InboxNews } from "@goober/protocol";
import { goTo, PROJECTS, placeOf } from "../nav/places.ts";
import { openMessage } from "../search/go.ts";
import { addressOfProgram } from "../session/address.ts";
import { call } from "../shell/engine.ts";
import { addressOf } from "../shell/routes.ts";

export interface WayThere {
  /** On its button. */
  label: string;
  go: () => Promise<void>;
}

/** Undefined for what is nowhere else than in the list. */
export function wayTo(item: InboxItem): WayThere | undefined {
  const { about, open, project_id: project } = item;
  const { session_id: session, run_id: run } = about;
  const to = (address: string, label = open.label): WayThere => ({
    label,
    go: async () => goTo(address),
  });
  switch (open.place) {
    case "run":
      if (run === null || project === null) return undefined;
      return {
        label: open.label,
        // By the run, because it has no terminal any more once it is over.
        go: async () =>
          goTo(await addressOfProgram("coding_run", run, project)),
      };
    case "chat":
      if (session === null) return undefined;
      return to(placeOf.thread(session, about.thread_id ?? undefined));
    case "plan":
      if (session !== null)
        return to(addressOf(PROJECTS, "session", session, "plan"));
      // A plan without a session has no page of its own.
      return project === null
        ? undefined
        : to(placeOf.projectPage(project), "Open project");
    case "project":
      return project === null ? undefined : to(placeOf.projectPage(project));
    case "limits":
      return to(addressOf("settings", "limits", "limits.daily_stop"));
    case "decision":
    case "request":
      return undefined;
  }
}

/** To what a piece of news is about. Undefined when that is nowhere. */
export function wayToNews({
  about,
  project_id: project,
}: InboxNews): WayThere["go"] | undefined {
  const { session_id: session, thread_id: thread, run_id: run } = about;
  if (run !== null && project !== null)
    return async () => goTo(await addressOfProgram("coding_run", run, project));
  if (session === null) return undefined;
  return async () => goTo(placeOf.thread(session, thread ?? undefined));
}

/**
 * To the message that asked for a decision, or to the conversation if there is
 * no message to show. Undefined when it was asked in none.
 */
export function wayToQuestion(item: InboxItem): WayThere["go"] | undefined {
  const { about, detail } = item;
  const { session_id: session, thread_id } = about;
  if (session === null || !("decision" in detail)) return undefined;
  const { message_id: id } = detail.decision;
  return async () => {
    if (id === null) goTo(placeOf.thread(session, thread_id ?? undefined));
    else openMessage((await call("message.get", { id })).value);
  };
}
