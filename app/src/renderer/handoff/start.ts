// Starting what is shown, and nothing else leads here than the button for it. The
// run gets a tab beside the page that it was started from. That covers nothing
// that is shown and takes no keyboard: the user may be reading or typing.

import type { CodingRun, HandoffDecisions } from "@goober/protocol";
import { marked } from "../identifiers/names.tsx";
import { explain, hasCode } from "../nav/data/problems.ts";
import { wayToProgram } from "../session/address.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { usualSize } from "../terminal/emulator/view.ts";
import type { Area } from "../workarea/data/area.ts";
import { areaOf, roomOnDisplay } from "../workarea/data/areas.ts";
import { readRuns } from "../workarea/data/runs.ts";
import { showTab, tabFor } from "../workarea/layout/tree.ts";
import {
  checkRoom,
  type OpenWhere,
  openTab,
  planOpening,
} from "../workarea/open-tab.ts";
import { planView, scrolled, showView } from "../workarea/plan/view.ts";
import { draftOf } from "./data/drafts.ts";
import { briefs, handoffOf } from "./data/handoffs.ts";
import { knownSends } from "./data/sends.ts";
import { AFTER, handedOff, notIn } from "./words.ts";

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
  backToPlan(session, run);
}

/**
 * Only for a click on Send. The text goes to the tool that the page has named. When that
 * has finished before, it has the text at once and its tab comes to the front, as after a
 * start. Otherwise the text waits, and the page says so: nothing moves for that.
 */
export async function sendToOpen(session: string): Promise<void> {
  const before = (knownSends(session) ?? []).map(({ send }) => send.id);
  const sent = await handoffOf(session).send(usualSize, before);
  if (sent === undefined) return;
  draftOf(session).drop();
  const { send, run, decisions_since: since } = sent;
  if (send.state !== "sent") {
    if (isNotToldAll(since)) {
      const later = [...since.decided, ...since.open];
      const questions = later.map(({ question }) => marked(question));
      toast({ text: notIn(questions) });
    }
    return;
  }
  briefs.forget(session);
  await openBeside(session, run, true);
  backToPlan(session, run);
}

/**
 * Once a tool has the text, the user wants to see the plan with its tasks again and not
 * what has gone already. That can be read from the run, and from the end of the plan.
 * The page stays only while it has something to say that nothing else does.
 */
export function backToPlan(session: string, { tool }: CodingRun): void {
  const handoff = handoffOf(session);
  const { stage } = handoff.state();
  const isAway = planView(session) !== "handoff";
  if (isAway || (stage.is === "started" && isNotToldAll(stage.since))) return;
  // From its top, which says that the tool is at work.
  scrolled.delete(`${session}/page`);
  showView(session, "page");
  handoff.leave();
  announce(`${handedOff(tool)}.`);
}

/** Something was decided while it started, and the tool has to hear it from the user. */
const isNotToldAll = (
  since: HandoffDecisions | undefined,
): since is HandoffDecisions =>
  since !== undefined && since.decided.length + since.open.length > 0;

/**
 * Its tab is there then, and takes no keyboard. With `isFront` it comes before what its
 * pane shows. That is for one that was open already: the user has worked with it, and has
 * just told it something.
 */
export async function openBeside(
  session: string,
  { id }: CodingRun,
  isFront = false,
): Promise<void> {
  const area = areaOf({ session });
  try {
    await openTab("coding_run", id, placeIn(area, session), {
      area,
      keyboard: false,
      behind: true,
    });
    if (!isFront) return;
    await area.change((now) => {
      const tab = tabFor(now, { kind: "coding_run", ref: id });
      return tab ? showTab(now, tab.id) : now;
    });
  } catch (error) {
    // One that was open can have its tab in another session. Nobody is taken there: the
    // plan says what it does, and has the way.
    if (hasCode(error, "tab_elsewhere")) return;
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
