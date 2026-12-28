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
import { listen } from "../../nav/data/workspace.ts";
import { toast } from "../../settings/parts/messages.ts";
import { call } from "../../shell/engine.ts";
import { usualSize } from "../../terminal/emulator/view.ts";
import type { Area } from "../../workarea/data/area.ts";
import { areaOf } from "../../workarea/data/areas.ts";
import { learnRun, readRuns } from "../../workarea/data/runs.ts";
import { checkRoom, openTab } from "../../workarea/open-tab.ts";
import { putSend } from "../data/reviews.ts";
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

const commentsIn = ({ parts }: ReviewPreview): ReadonlySet<string> =>
  new Set(parts.flatMap(({ comment_id }) => comment_id ?? []));

/** Send exactly this. It throws when nothing was sent. */
export async function sendShown(
  preview: ReviewPreview,
  session: string | undefined,
): Promise<ReviewSent> {
  const { preview_id, how } = preview;
  const area = session === undefined ? undefined : areaOf({ session });
  // Whatever stands in the way of a tab is said before anything runs.
  if (area && how === "starts") checkRoom(area, RUN);
  const params = { preview_id, ...usualSize };
  const { seq, value } = await call("review.send", params);
  putSend(value.send, commentsIn(preview));
  if (value.run === null) return value;
  learnRun({ seq, value: value.run });
  if (how === "starts" && area) await openBehind(area, value.run);
  return value;
}

/**
 * Say that it waits, for as long as that is so. When it goes while somebody can
 * still read that, they read that it has gone.
 */
export function sayItWaits({ id, reason }: ReviewSend, who: string): void {
  const dismiss = toast({ text: SENT.waits(who, reason) });
  const stop = listen((message) => {
    const isAboutIt = message.push === "event" && message.entity_id === id;
    // An engine that was started again sends nothing that waited before.
    if (!isAboutIt && message.push !== "subscribed") return;
    stop();
    const hasGone = isAboutIt && message.kind === "review_send.sent";
    if (dismiss() && hasGone) toast({ text: SENT.now(who) });
  });
}

/** A text that waits, although the tool didn't finish by itself. */
export async function sendNow({ id }: ReviewSend): Promise<void> {
  const { value } = await call("review.send_now", { id, ...usualSize });
  putSend(value.send);
}

/** Before it goes, when it didn't go, or when nobody knows that it was read. */
export async function cancelSend({ id, state }: ReviewSend): Promise<void> {
  putSend((await call("review.cancel", { id })).value);
  if (state === "queued") toast({ text: SENT.canceled });
}

/** The user takes it to the tool. */
export async function sayCopied(preview: ReviewPreview): Promise<void> {
  const { preview_id } = preview;
  const { value } = await call("review.copied", { preview_id });
  putSend(value, commentsIn(preview));
}

/** `close` is what has to go away for it to be seen. */
export function showTerminal(id: string | null, close?: () => void): void {
  const run = id === null ? undefined : readRuns().get(id);
  if (run === undefined) return;
  close?.();
  void showRun(run);
}
