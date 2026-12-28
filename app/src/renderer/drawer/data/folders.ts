// Which folder the drawer shows. It asks the engine for the folders of the
// project, and nobody else: a project can have none, one or several, and a build
// can have one for itself.

import type { Drawer, ProjectFolder } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { Asked } from "../../nav/data/asked.ts";
import { call } from "../../shell/engine.ts";

/** Several events come at once. */
const TOGETHER_MS = 100;
const ABOUT = ["workspace", "worktree", "project"];

const all = new Map<string, Asked<readonly ProjectFolder[]>>();

function foldersOf(project: string): Asked<readonly ProjectFolder[]> {
  const asked =
    all.get(project) ??
    new Asked(
      () => call("workspace.folders", { project_id: project }),
      (message) =>
        message.push === "event" && ABOUT.includes(message.entity_type),
      TOGETHER_MS,
    );
  all.set(project, asked);
  return asked;
}

/** For whoever needs them once, for something that the user does. */
export function foldersNow(project: string): Promise<readonly ProjectFolder[]> {
  const asked = foldersOf(project);
  const now = asked.isFresh() ? asked.now() : undefined;
  return now
    ? Promise.resolve(now)
    : call("workspace.folders", { project_id: project });
}

/** Undefined until it is known. */
export function useFolders(
  project: string,
): readonly ProjectFolder[] | undefined {
  const { watch, now } = foldersOf(project);
  return useSyncExternalStore(watch, now, now);
}

/**
 * The one that was chosen, as long as it is there, and without a choice that of
 * the project. The drawer never goes to another one by itself.
 */
export const shownOf = (
  folders: readonly ProjectFolder[],
  { folder }: Pick<Drawer, "folder">,
): ProjectFolder | undefined =>
  folders.find(({ id }) => id === folder) ??
  folders.find(({ kind }) => kind === "project");
