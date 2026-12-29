// One line about the folder of a project when there is something to say: what
// is going on, and what is safe. The page of the project has more below it, and
// other pages lead there.

import type { Project, ProjectFolder, WorkspaceState } from "@goober/protocol";
import { useEffect } from "react";
import { Refusal } from "../nav/data/problems.ts";
import { findWorkspace } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { useUnmade } from "./unmade.ts";
import { CAN_TALK, FOLDER } from "./words.ts";

/** Nothing for `ready`. */
const LINES: Partial<Record<WorkspaceState, string>> = {
  creating: "Goober is still making this project's folder.",
  setup_running: "The setup of this project's folder is running.",
  setup_failed: "The setup of this project's folder didn't finish.",
  missing: "This project's folder isn't where it was.",
  removing: "Goober is moving this project's folder to the Trash.",
  trashed: "This project's folder is in the Trash.",
  forgotten: "Goober doesn't know this project's folder any more.",
};

/** While its setup runs, and after that failed, the files are there already. */
const HAS_FILES: readonly WorkspaceState[] = [
  "ready",
  "setup_running",
  "setup_failed",
];

/** Why nothing in the folder can be named or used. Undefined where it can. */
export const filesMissing = (state: WorkspaceState): string | undefined =>
  HAS_FILES.includes(state)
    ? undefined
    : `${LINES[state]} Until it is there, its files and skills can't be used here.`;

/** The same for one that git could never make, or never finished. */
const UNMADE_LINES: typeof LINES = {
  missing: "Goober couldn't make this project's folder.",
  setup_failed: "Git didn't finish this project's folder.",
};

/**
 * The same with what stays as it is. Undefined for `ready`, and as long as
 * nobody knows whether a folder that isn't there has ever been.
 */
function lineOf(
  state: WorkspaceState,
  project: Project["state"],
  unmade: boolean | undefined,
): string | undefined {
  if (unmade === undefined) return undefined;
  const line = (unmade ? UNMADE_LINES : LINES)[state];
  return (
    line && `${line} ${project === "open" ? CAN_TALK : "Its sessions stay."}`
  );
}

/** The line about any folder that belongs to a project. */
export function useLineFor(
  { state: project, workspace }: Project,
  { id, state }: ProjectFolder,
): string | undefined {
  const { unmade } = useUnmade(workspace);
  // Every other one has a log of its own.
  return lineOf(state, project, id === workspace.id ? unmade : false);
}

/**
 * The state of a project's folder in words. The engine only looks for it when
 * somebody asks, so whoever shows this asks. What it finds comes as an event.
 */
export function useFolder(project: Project) {
  const { id, kind, path, state } = project.workspace;
  const known = path !== "purged";
  const { unmade } = useUnmade(project.workspace);
  useEffect(() => {
    // When it can't look, there is nothing new to say.
    if (known) findWorkspace(id).catch(() => {});
  }, [id, known]);
  return {
    /** Whether Goober still has where the folder is. */
    known,
    line: known ? lineOf(state, project.state, unmade) : undefined,
    /** Look again, because the user says that it is back. */
    async look(): Promise<void> {
      const found = await findWorkspace(id);
      if (found === "there") announce("The folder is back.");
      if (found === "gone")
        throw new Refusal(
          kind === "worktree"
            ? `Goober doesn't find the workspace there. If you have put the folder back, git may have lost track of it: choose ${FOLDER.rebuild}, and Goober takes it as it is.`
            : `It still isn't there. Put it back where it was, and choose ${FOLDER.check}.`,
        );
      if (found === "unknown")
        throw new Refusal(
          "Goober can't tell right now. If the folder is on another drive, attach it first.",
        );
    },
  };
}

export function WorkspaceLine({ project }: { project: Project }) {
  const { line } = useFolder(project);
  if (line === undefined) return null;
  return (
    <div className="card" data-workspace={project.workspace.state}>
      <p className="workspace-line" role="status">
        {line}
      </p>
      <ButtonLink href={placeOf.projectPage(project.id)}>
        See what you can do
      </ButtonLink>
    </div>
  );
}
