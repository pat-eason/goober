// The ways from the work in a project to where it can be seen.

import type { DrawerPart } from "@goober/protocol";
import { wantFind } from "../drawer/data/find.ts";
import { foldersNow, shownOf } from "../drawer/data/folders.ts";
import { showInDrawer } from "../drawer/wanted.ts";
import { showWaiting } from "../inbox/view.ts";
import { explain } from "../nav/data/problems.ts";
import { readAll } from "../nav/data/workspace.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { wayToProgram } from "../session/address.ts";
import { beginSessionFor, NO_FOLDER } from "../session/begin.ts";
import { lastSessionOf } from "../session/last.ts";
import { toast } from "../settings/parts/messages.ts";
import type { Way } from "./state.ts";

const say = (error: unknown) => toast({ text: explain(error) });

export function goThe({ kind, id }: Way, project: string): void {
  if (kind === "item") showWaiting(id);
  else if (kind === "session") goTo(placeOf.session(id));
  else
    wayToProgram(kind, id, project)
      .then((go) => go())
      .catch(say);
}

/** The sessions that begin right now, by project. A second click means the same. */
const beginning = new Map<string, Promise<string>>();

function beginToLook(project: string): Promise<string> {
  const begins =
    beginning.get(project) ??
    beginSessionFor(project).finally(() => beginning.delete(project));
  beginning.set(project, begins);
  return begins;
}

/**
 * The drawer is that of a session, so it opens in the one that was used last. When
 * there is none, one begins for it: somebody who has just opened the branch of a
 * colleague wants to see what is in it before anything else.
 */
export async function openDrawerIn(
  project: string,
  part: DrawerPart,
): Promise<void> {
  const last = await lastSessionOf(project);
  const { state } = readAll("projects").get(project)?.workspace ?? {};
  if (last === undefined && (state === undefined || NO_FOLDER.has(state))) {
    // The page says how to get the folder.
    goTo(placeOf.newIn(project));
    return;
  }
  const session = last ?? (await beginToLook(project));
  showInDrawer(session, part, () => {
    const address = placeOf.session(session);
    // Going back leads to what was before, and not to another new session.
    if (location.hash === placeOf.newIn(project)) location.replace(address);
    else goTo(address);
  });
}

export function goToDrawer(project: string, part: DrawerPart): void {
  openDrawerIn(project, part).catch(say);
}

/** The same with the keyboard in the field that looks through all of its files. */
export function goToFind(project: string): void {
  openDrawerIn(project, "files")
    .then(async () => {
      const folder = shownOf(await foldersNow(project), { folder: null });
      if (folder?.state === "ready") wantFind(folder.id);
    })
    .catch(say);
}
