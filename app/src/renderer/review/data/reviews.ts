// The comments of each folder that is on display, and what is being written about
// it. The engine looks at the files to say which lines have changed, so it is asked
// again whenever something in the folder has, as for everything else about it.

import type {
  ReviewComment,
  ReviewInThread,
  ReviewList,
  ReviewSend,
} from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { Look } from "../../drawer/data/look.ts";
import { type OpenFolder, useLook } from "../../drawer/data/open.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { listen } from "../../nav/data/workspace.ts";
import { toast } from "../../settings/parts/messages.ts";
import { call, EngineError } from "../../shell/engine.ts";
import { deleted, SPLIT, stillThere } from "../words.ts";
import { byPlace, withSend } from "./items.ts";
import { Pad, type Writing } from "./pad.ts";

const looks = new Map<string, { open: OpenFolder; look: Look<ReviewList> }>();

export function reviewOf(open: OpenFolder): Look<ReviewList> {
  const there = looks.get(open.id);
  if (there?.open === open) return there.look;
  const params = { workspace_id: open.id };
  const look = new Look(async () => (await call("review.list", params)).value);
  // For as long as there is this folder. While nobody looks it asks nothing.
  open.follow(look);
  looks.set(open.id, { open, look });
  return look;
}

/** All of a folder, for something that the user does. */
export const reviewNow = async (folder: string): Promise<ReviewList> =>
  (await call("review.list", { workspace_id: folder })).value;

/** Undefined until they are known. */
export const useReviewList = (open: OpenFolder): ReviewList | undefined =>
  useLook(reviewOf(open)).answer;

listen((message) => {
  if (message.push === "subscribed") {
    for (const { look } of looks.values()) look.refresh();
    pad.keepAll();
  }
  if (message.push !== "event") return;
  const { entity_type, kind, data } = message;
  if (kind === "project.purged") void forgetPurged();
  if (
    entity_type.startsWith("review_") &&
    typeof data.workspace_id === "string"
  )
    looks.get(data.workspace_id)?.look.refresh();
});

/** A purge takes all copies, so this window keeps none of a folder that is gone. */
async function forgetPurged(): Promise<void> {
  const folders = new Set([...looks.keys(), ...pad.folders()]);
  for (const folder of folders)
    await reviewNow(folder).catch((error) => {
      if (!hasCode(error, "workspace_not_found")) return;
      looks.delete(folder);
      pad.forget(folder);
    });
}

/** Show it as it is now, before the list says so. */
function put(comment: ReviewComment, folder: string): ReviewComment {
  looks.get(folder)?.look.change((list) => {
    const before = list.comments.find(({ id }) => id === comment.id);
    // Whoever has just written about a line has it before their eyes.
    const lines = before?.lines ?? "current";
    const others = list.comments.filter(({ id }) => id !== comment.id);
    const comments = [...others, { ...comment, lines }];
    comments.sort((a, b) => byPlace(a.place, b.place));
    return { ...list, comments };
  });
  return comment;
}

/** The same for a send. `goes` are the comments that are in a new one. */
export function putSend(
  send: ReviewSend,
  goes: ReadonlySet<string> = new Set(),
): void {
  const at = looks.get(send.workspace_id);
  at?.look.change((list) => withSend(list, send, goes));
}

/** The folder that a comment is about, among those on display. */
const folderOf = (comment: string): string =>
  [...looks].find(([, { look }]) =>
    look.seen().answer?.comments.some(({ id }) => id === comment),
  )?.[0] ?? "";

/** It says in which threads it still is. */
async function deleteComment({
  id,
}: ReviewComment): Promise<readonly ReviewInThread[]> {
  const { value } = await call("review.delete", { id });
  looks.get(folderOf(id))?.look.change((list) => ({
    ...list,
    comments: list.comments.filter((it) => it.id !== id),
  }));
  if (!value.finished) toast({ text: stillThere(value.blocked_by) });
  return value.threads;
}

/**
 * The same with a way back. What comes back is a draft. `keeps` is what the tool or
 * the agent is called that has got it, which nobody can take back.
 */
export async function takeAway(
  comment: ReviewComment,
  folder: string,
  keeps: string | undefined,
): Promise<void> {
  const threads = await deleteComment(comment);
  const { place, quote, body } = comment;
  toast({
    text: deleted(keeps, threads.length > 0),
    undo: async () => {
      const again = { workspace_id: folder, place, body };
      const client_id = crypto.randomUUID();
      const params = { ...again, client_id, ...(quote !== null && { quote }) };
      put((await call("review.add", params)).value, folder);
    },
  });
}

export async function markDone(id: string, done: boolean): Promise<void> {
  const folder = folderOf(id);
  put((await call("review.mark_done", { id, done })).value, folder);
}

export const pad = new Pad({
  add: async (params) =>
    put((await call("review.add", params)).value, params.workspace_id),
  update: async (params) =>
    put((await call("review.update", params)).value, folderOf(params.id)),
  delete: deleteComment,
  codeOf: (error) => (error instanceof EngineError ? error.code : undefined),
  split: () => void toast({ text: SPLIT }),
});
window.addEventListener("pagehide", () => pad.keepAll());

export const useWritings = (folder: string): readonly Writing[] =>
  useSyncExternalStore(pad.watch, () => pad.in(folder));
