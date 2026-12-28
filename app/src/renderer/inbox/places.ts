// Where an item leads: the place that the engine names, as an address. Going
// there is all that happens. Nothing is typed there and nothing is answered.

import type { InboxItem, InboxNews } from "@goober/protocol";
import { goToPlanOf } from "../decisions/way.ts";
import { goTo, PROJECTS, placeOf } from "../nav/places.ts";
import { openMessage } from "../search/go.ts";
import { wayToProgram } from "../session/address.ts";
import { COUNTED } from "../settings/limit-units.ts";
import { call } from "../shell/engine.ts";
import { addressOf } from "../shell/routes.ts";

/** A tab where something is answered. */
export type AnsweredIn =
  | { kind: "coding_run"; ref: string; project: string }
  | { kind: "session" | "thread" | "plan"; ref: string; session: string };

/**
 * Where an item is answered, for the key that leads to the next one. Undefined
 * is on Home: for a decision, also when it was asked in the tab in front, and
 * for everything that has no tab.
 */
export function answeredIn({
  about,
  open,
  detail,
  project_id: project,
}: InboxItem): AnsweredIn | undefined {
  const { session_id: session, thread_id: thread, run_id: run } = about;
  if (open.place === "run" && run !== null && project !== null)
    return { kind: "coding_run", ref: run, project };
  if (open.place === "plan" && session !== null)
    return { kind: "plan", ref: session, session };
  // Above the message box of the chat are the same buttons as on Home.
  if ("spending" in detail && session !== null)
    return thread === null
      ? { kind: "session", ref: session, session }
      : { kind: "thread", ref: thread, session };
  return undefined;
}

export interface WayThere {
  /** On its button. */
  label: string;
  go: () => Promise<void>;
}

/** For what the engine calls "Open decision". Its answers are on the list too. */
const MORE_WAYS = "More ways to answer";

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
        go: async () => (await wayToProgram("coding_run", run, project))(),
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
    case "limits": {
      const isPlan =
        "spending" in item.detail && item.detail.spending.plan_today;
      const [, stops] = COUNTED[isPlan ? "requests" : "dollars"].cards;
      return to(addressOf("settings", "limits", stops.id));
    }
    case "decision": {
      const go = wayToQuestion(item);
      return go && { label: MORE_WAYS, go };
    }
    case "request":
      return undefined;
  }
}

/** To the coding tool that an item is about, with what has changed beside it. */
export function wayToChanges({
  about: { run_id: run },
  project_id: project,
}: InboxItem): WayThere["go"] | undefined {
  if (run === null || project === null) return undefined;
  return async () =>
    (await wayToProgram("coding_run", run, project, "changes"))();
}

/** To what a piece of news is about. Undefined when that is nowhere. */
export function wayToNews({
  about,
  project_id: project,
}: InboxNews): WayThere["go"] | undefined {
  const { session_id: session, thread_id: thread, run_id: run } = about;
  if (run !== null && project !== null)
    return async () => (await wayToProgram("coding_run", run, project))();
  if (session === null) return undefined;
  return async () => goTo(placeOf.thread(session, thread ?? undefined));
}

/**
 * To the message that asked for a decision, or to its plan when none did. Undefined
 * for what is no decision.
 */
export function wayToQuestion({
  detail,
}: InboxItem): WayThere["go"] | undefined {
  if (!("decision" in detail)) return undefined;
  const { decision } = detail;
  const { message_id: id, set_aside } = decision;
  return async () => {
    if (id === null || set_aside) goToPlanOf(decision);
    else openMessage((await call("message.get", { id })).value);
  };
}
