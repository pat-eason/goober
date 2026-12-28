// What Return does with each row, and the words for it. The two are side by side
// so that nothing says one thing and does another.

import type { Message, SearchHit, SearchKind } from "@goober/protocol";
import { showMessage } from "../chat/data/talk.ts";
import { wantFind } from "../drawer/data/find.ts";
import { openFile } from "../files/open.ts";
import { addToMessageBox } from "../home/start.tsx";
import { marked } from "../identifiers/names.tsx";
import { explain, hasCode } from "../nav/data/problems.ts";
import { readAll } from "../nav/data/workspace.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { lastSessionOf } from "../session/last.ts";
import { toast } from "../settings/parts/messages.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { goToArea } from "../workspaces/making.ts";
import type { Inside, Row } from "./data/results.ts";
import { type Here, ownOf } from "./entries.ts";

const THINGS: Record<SearchKind, string> = {
  session: "Open session",
  message: "Go to message",
  thread: "Open thread",
  project: "Open project",
  channel: "Open channel",
  agent: "Open agent",
  file: "Open file",
  plan_document: "Open plan",
};

/** A file opens as a tab of a session, and there has to be one for that. */
export const hasPlace = (hit: { project_id: string | null }): boolean =>
  [...readAll("sessions").values()].some(
    ({ state, project_id }) =>
      state === "open" && project_id === hit.project_id,
  );

/** On the button, and at the bottom. `on` is how a switch is now. */
export function doesOf(row: Row, on: boolean): string {
  switch (row.kind) {
    case "more":
      return "Show them";
    case "inside":
      return "Find in files";
    case "start":
      return "Put it in the message box";
    case "assistant":
      return `Ask ${row.asked.name}`;
    case "setting":
    case "action":
    case "running": {
      const own = ownOf(row);
      if (own?.flip) return on ? "Turn off" : "Turn on";
      return own?.does ?? "Open";
    }
    case "file":
      return hasPlace(row.hit) ? THINGS.file : "Open its project";
    default:
      return THINGS[row.kind];
  }
}

/**
 * Whether Return leads somewhere and changes nothing. Only that is done for
 * somebody who pressed it before the row was there to be read.
 */
export function isPlace(row: Row): boolean {
  if ("hit" in row || row.kind === "inside") return true;
  const own = ownOf(row);
  return own !== undefined && own.flip === undefined && !own.changes;
}

/** Of everything that is not somewhere in a session. */
export function addressOfThing(
  kind: Exclude<SearchKind, "message" | "file" | "plan_document">,
  { id, session_id }: SearchHit,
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
  }
}

/**
 * Where something of a project opens that is in no session: in the one that the
 * user is in, if it is of that project, or else in the one that was used last.
 */
const sessionFor = async (
  project: string,
  here: Here,
): Promise<string | undefined> =>
  here.project === project && here.session !== undefined
    ? here.session
    : await lastSessionOf(project);

/** In the plan of its session, where the user goes on with it. */
export async function openPlanFound(hit: SearchHit, here: Here): Promise<void> {
  const project = hit.project_id ?? "";
  const session = hit.session_id ?? (await sessionFor(project, here));
  goTo(session ? placeOf.document(session, hit.id) : placeOf.project(project));
}

/** Without a session there is only the project to go to. */
export async function openFound(
  hit: SearchHit,
  here: Here,
  line?: number,
): Promise<void> {
  const project = hit.project_id ?? "";
  // The id of a file is that of its folder, and then its path.
  const [folder = ""] = hit.id.split("/", 1);
  const path = hit.id.slice(folder.length + 1);
  const session = await sessionFor(project, here);
  if (session === undefined) return goTo(placeOf.project(project));
  const area = areaOf({ session });
  try {
    await goToArea(placeOf.session(session), area);
    const at = { session, folder, path };
    await openFile(area, at, "whole", { keep: true, keyboard: true, line });
  } catch (error) {
    // The search is gone by then, so it says what it was about.
    const name = marked(path.slice(path.lastIndexOf("/") + 1));
    const isGone = hasCode(error, "file_not_found");
    toast({ text: isGone ? `${name} isn't there any more.` : explain(error) });
  }
}

/** Its line is shown first, and goes to it as soon as it is on the screen. */
export function openMessage(message: Message): void {
  const { id, session_id: session, thread_id, place } = message;
  const thread = thread_id ?? undefined;
  if (place !== null) showMessage({ session, thread }, { id, place });
  goTo(placeOf.thread(session, thread));
}

/** In the files of a project, beside a session of it. */
export async function findInside(
  text: string,
  { project, session }: Inside,
): Promise<void> {
  try {
    await goToArea(placeOf.session(session), areaOf({ session }));
    wantFind(project.workspace.id, text);
  } catch (error) {
    toast({ text: explain(error) });
  }
}

/** The words of somebody who found nothing go where they can become a session. */
export function startAbout(text: string, here: Here): void {
  addToMessageBox(text);
  ownOf({ key: "action new-session" })?.run(here);
}
