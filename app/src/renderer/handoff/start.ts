// Starting what is shown, and nothing else leads here than the button for it. The
// run gets a tab beside the page that it was started from. That covers nothing
// that is shown and takes no keyboard: the user may be reading or typing.

import type { CodingRun } from "@goober/protocol";
import { explain } from "../nav/data/problems.ts";
import { wayToProgram } from "../session/address.ts";
import { toast } from "../settings/parts/messages.ts";
import type { Area } from "../workarea/data/area.ts";
import { areaOf, roomOnDisplay } from "../workarea/data/areas.ts";
import { readRuns } from "../workarea/data/runs.ts";
import { tabFor } from "../workarea/layout/tree.ts";
import {
  checkRoom,
  type OpenWhere,
  openTab,
  planOpening,
} from "../workarea/open-tab.ts";
import { draftOf } from "./data/drafts.ts";
import { briefs, handoffOf } from "./data/handoffs.ts";
import { AFTER } from "./words.ts";

/** For a window that can't say how much room there is. The tab corrects it. */
const USUAL = { cols: 80, rows: 24 };

/** Beside the plan, or beside the session when the user has closed that. */
function placeIn(area: Area, session: string): OpenWhere {
  const { layout } = area.state();
  const tab =
    layout &&
    (tabFor(layout, { kind: "plan", ref: session }) ??
      tabFor(layout, { kind: "session", ref: session }));
  return tab ? { beside: tab.id } : "pane_in_use";
}

/** What it will have room for, so that its program begins with that. */
function sizeIn(area: Area, session: string) {
  const opened = planOpening(area, placeIn(area, session));
  return (opened && roomOnDisplay(area, opened)) ?? USUAL;
}

/**
 * Only for a click on Start. It throws what stands in the way of a tab before
 * anything runs. What came of the start itself is in the handoff.
 */
export async function startShown(session: string): Promise<void> {
  const area = areaOf({ session });
  checkRoom(area, "coding_run");
  const size = sizeIn(area, session);
  const run = await handoffOf(session).start(size, readRuns().keys());
  if (run === undefined) return;
  draftOf(session).drop();
  // The text was used. The next build is about something else.
  briefs.forget(session);
  await openBeside(session, run);
}

async function openBeside(session: string, { id }: CodingRun): Promise<void> {
  const area = areaOf({ session });
  try {
    await openTab("coding_run", id, placeIn(area, session), {
      area,
      keyboard: false,
      behind: true,
    });
  } catch (error) {
    // Another window took the last place meanwhile. It runs all the same.
    toast({ text: `${explain(error)} ${AFTER.noTab}` });
  }
}

/** Take the user to the terminal of a build, wherever its tab is. */
export async function showRun({
  id,
  project_id,
}: Pick<CodingRun, "id" | "project_id">): Promise<void> {
  try {
    (await wayToProgram("coding_run", id, project_id))();
  } catch (error) {
    toast({ text: explain(error) });
  }
}
