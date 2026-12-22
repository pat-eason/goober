// What Return does with each row, and the words for it. The two are side by side
// so that nothing says one thing and does another.

import type { Message, SearchHit, SearchKind } from "@goober/protocol";
import { addToMessageBox } from "../home/start.tsx";
import { goTo, placeOf } from "../nav/places.ts";
import { goToMessage } from "../threads/begins.tsx";
import type { Row } from "./data/results.ts";
import { type Here, ownOf } from "./entries.ts";

const THINGS: Record<SearchKind, string> = {
  session: "Open session",
  message: "Go to message",
  thread: "Open thread",
  project: "Open project",
  channel: "Open channel",
  agent: "Open agent",
  // There is no place that shows one yet.
  file: "Open its project",
};

/** On the button, and at the bottom. `on` is how a switch is now. */
export function doesOf(row: Row, on: boolean): string {
  switch (row.kind) {
    case "more":
      return "Show them";
    case "start":
      return "Put it in the message box";
    case "assistant":
      return `Ask ${row.asked.name}`;
    case "setting":
    case "action": {
      const own = ownOf(row);
      if (own?.flip) return on ? "Turn off" : "Turn on";
      return own?.does ?? "Open";
    }
    default:
      return THINGS[row.kind];
  }
}

/**
 * Whether Return leads somewhere and changes nothing. Only that is done for
 * somebody who pressed it before the row was there to be read.
 */
export function isPlace(row: Row): boolean {
  if ("hit" in row) return true;
  const own = ownOf(row);
  return own !== undefined && own.flip === undefined && !own.changes;
}

/** Of everything but a message, whose place has to be asked for first. */
export function addressOfThing(
  kind: Exclude<SearchKind, "message">,
  { id, session_id, project_id }: SearchHit,
): string {
  switch (kind) {
    case "session":
      return placeOf.session(id);
    case "thread":
      return placeOf.thread(session_id ?? "", id);
    case "project":
      return placeOf.project(id);
    case "channel":
      return placeOf.channel(id);
    case "agent":
      return placeOf.agent(id);
    case "file":
      return placeOf.project(project_id ?? "");
  }
}

export function openMessage(message: Message): void {
  const { session_id, thread_id, place } = message;
  if (place === null) goTo(placeOf.thread(session_id, thread_id ?? undefined));
  else goToMessage(session_id, thread_id, message);
}

/** The words of somebody who found nothing go where they can become a session. */
export function startAbout(text: string, here: Here): void {
  addToMessageBox(text);
  ownOf({ key: "action new-session" })?.run(here);
}
