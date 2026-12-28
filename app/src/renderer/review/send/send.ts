// Sending what is shown, and what can be done with a text that still waits. Only
// for a click or a key of the user: the app's main process looks for one too.

import type {
  CodingRun,
  ReviewPreview,
  ReviewSend,
  ReviewSent,
} from "@goober/protocol";
import { showRun } from "../../handoff/start.ts";
import { explain } from "../../nav/data/problems.ts";
import { toast } from "../../settings/parts/messages.ts";
import { call } from "../../shell/engine.ts";
import { usualSize } from "../../terminal/emulator/view.ts";
import type { Area } from "../../workarea/data/area.ts";
import { areaOf } from "../../workarea/data/areas.ts";
import { learnRun, readRuns } from "../../workarea/data/runs.ts";
import { checkRoom, openTab } from "../../workarea/open-tab.ts";
import { SENT } from "./words.ts";

const RUN = "coding_run";

/** The tool goes on in its tab. The user stays with the change. */
async function openBehind(area: Area, { id }: CodingRun): Promise<void> {
  try {
    await openTab(RUN, id, "behind", { area });
  } catch (error) {
    // Another window took the last place meanwhile. It runs all the same.
    toast({ text: explain(error) });
  }
}

/** Send exactly this. It throws when nothing was sent. */
export async function sendShown(
  { preview_id, how }: ReviewPreview,
  session: string | undefined,
): Promise<ReviewSent> {
  const area = session === undefined ? undefined : areaOf({ session });
  // Whatever stands in the way of a tab is said before anything runs.
  if (area && how === "starts") checkRoom(area, RUN);
  const params = { preview_id, ...usualSize };
  const { seq, value } = await call("review.send", params);
  if (value.run === null) return value;
  learnRun({ seq, value: value.run });
  if (how === "starts" && area) await openBehind(area, value.run);
  return value;
}

/** A text that waits, although the tool didn't finish by itself. */
export async function sendNow({ id }: ReviewSend): Promise<void> {
  await call("review.send_now", { id, ...usualSize });
}

/** Before it goes, when it didn't go, or when nobody knows that it was read. */
export async function cancelSend({ id, state }: ReviewSend): Promise<void> {
  await call("review.cancel", { id });
  if (state === "queued") toast({ text: SENT.cancelled });
}

/** The user takes it to the tool. */
export async function sayCopied({ preview_id }: ReviewPreview): Promise<void> {
  await call("review.copied", { preview_id });
}

export function showTerminal(id: string | null, close: () => void): void {
  const run = id === null ? undefined : readRuns().get(id);
  if (run === undefined) return;
  close();
  void showRun(run);
}
