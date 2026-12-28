// What the user does with a document other than writing in it. Each is one call, and
// the page has what became of it before the keyboard goes on.

import type { PlanDocument, TextPurge, Versioned } from "@goober/protocol";
import { hasCode } from "../../../../nav/data/problems.ts";
import { call } from "../../../../shell/engine.ts";
import { type Plan, putOnShelf, readAnew } from "./documents.ts";

async function settled(
  change: Promise<Versioned<PlanDocument>>,
): Promise<PlanDocument> {
  const { value } = await change;
  putOnShelf(value);
  // It is only drawn sooner with this. An event brings it as well.
  await readAnew(value.id).catch(() => {});
  return value;
}

/** Only for a version that was on the screen, and not because it was opened. */
export const markRead = (id: string, version: number): Promise<PlanDocument> =>
  settled(call("docs.seen", { id, version, read_it: true }));

/** It is on the screen. That says nothing of whether anybody has read it. */
export const noteSeen = async (id: string, version: number): Promise<void> => {
  const { value } = await call("docs.seen", { id, version });
  putOnShelf(value);
};

/**
 * Whether it was done. It can be over in the meantime, and then the page has to
 * say what is true by now before anybody says why.
 */
export async function take(
  of: string,
  proposal_id: string,
): Promise<PlanDocument> {
  try {
    return await settled(call("docs.take", { proposal_id }));
  } catch (error) {
    if (hasCode(error, "proposal_stale")) await readAnew(of).catch(() => {});
    throw error;
  }
}

export const leave = (proposal_id: string): Promise<PlanDocument> =>
  settled(call("docs.leave", { proposal_id }));

/** `now` is the newest version that was on the screen. */
export const goBackTo = (
  id: string,
  version: number,
  now: number,
): Promise<PlanDocument> =>
  settled(call("docs.restore", { id, version, base_version: now }));

export const archive = (id: string): Promise<PlanDocument> =>
  settled(call("docs.archive", { id }));

export const unarchive = (id: string): Promise<PlanDocument> =>
  settled(call("docs.unarchive", { id }));

export const moveTo = (
  id: string,
  from_session: Plan,
  to_session: Plan,
): Promise<PlanDocument> =>
  settled(call("docs.move", { id, from_session, to_session }));

export const purge = async (id: string): Promise<TextPurge> =>
  (await call("docs.purge", { id })).value;
