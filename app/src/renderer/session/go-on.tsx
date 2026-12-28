// Where a click on a project leads: to the session that was used last in it. One
// without a session shows where the first one begins, also while its folder is
// still being made: the line above the tabs says so. The page of the project is
// for when there is something to do about its folder.

import type { Project, WorkspaceState } from "@goober/protocol";
import { useEffect } from "react";
import { placeOf } from "../nav/places.ts";
import { lastSessionOf } from "./last.ts";

/** A new session here could talk, but nothing could run beside it. */
const NO_FOLDER: ReadonlySet<WorkspaceState> = new Set([
  "missing",
  "removing",
  "trashed",
  "forgotten",
]);

async function whereFrom({ id, state, workspace }: Project): Promise<string> {
  if (state === "closed" || workspace.state === "setup_failed")
    return placeOf.projectPage(id);
  const session = await lastSessionOf(id);
  if (session !== undefined) return placeOf.session(session);
  return NO_FOLDER.has(workspace.state)
    ? placeOf.projectPage(id)
    : placeOf.newIn(id);
}

export function GoOn({ project }: { project: Project }) {
  // biome-ignore lint/correctness/useExhaustiveDependencies: once, as it is now.
  useEffect(() => {
    let isWanted = true;
    void whereFrom(project).then((address) => {
      // Going back does not lead here, where nobody could stay.
      if (isWanted) location.replace(address);
    });
    return () => {
      isWanted = false;
    };
  }, [project.id]);
  return null;
}
