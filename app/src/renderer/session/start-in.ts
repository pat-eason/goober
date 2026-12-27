// Starting a coding tool or a terminal in a project from somewhere else: from its
// menu, from the search, or from the page of a session that is still to begin.
// Only what the user has pressed comes here.

import { placeOf } from "../nav/places.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { goAndStart } from "../workspaces/making.ts";
import type { Work } from "../workspaces/when-ready.ts";
import { beginSessionFor } from "./begin.ts";
import { lastSessionOf } from "./last.ts";

/** Go to this session and start it there. */
export const startThere = (
  session: string,
  project: string,
  work: Work,
): Promise<void> =>
  goAndStart(placeOf.session(session), areaOf({ session }), project, work);

/** Go to where the user was last in the project and start it there. */
export async function startIn(project: string, work: Work): Promise<void> {
  const last = await lastSessionOf(project);
  const session = last ?? (await beginSessionFor(project, work));
  await startThere(session, project, work);
}

/** The same from the page of a new session, which this one takes the place of. */
export async function startHere(project: string, work: Work): Promise<void> {
  const session = await beginSessionFor(project, work);
  // Going back leads to what was before, and not to another new session.
  if (location.hash === placeOf.newIn(project))
    location.replace(placeOf.session(session));
  await startThere(session, project, work);
}
