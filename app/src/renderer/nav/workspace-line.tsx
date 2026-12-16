// One line about the folder of a project when there is something to say: what
// is going on, what is safe, and what can be done.

import type { Project, WorkspaceState } from "@goober/protocol";
import { useEffect } from "react";
import { announce } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { Refusal } from "./data/problems.ts";
import { findWorkspace } from "./data/workspace.ts";

/** Nothing for `ready`. */
const LINES: Partial<Record<WorkspaceState, string>> = {
  creating: "Goober is still making this project's folder.",
  setup_running: "The setup of this project's folder is running.",
  setup_failed:
    "The setup of this project's folder didn't finish. What is in the folder stays.",
  missing:
    "This project's folder isn't where it was. Put it back and look again.",
  removing: "Goober is moving this project's folder to the Trash.",
  trashed: "This project's folder is in the Trash.",
  forgotten: "Goober doesn't know this project's folder any more.",
};

export function WorkspaceLine({
  project: {
    state: project,
    workspace: { id, path, state },
  },
}: {
  project: Project;
}) {
  const { busy, problem, run } = useAction();
  const known = path !== "purged";
  useEffect(() => {
    // The engine only looks when somebody asks. What it finds comes as an event,
    // and when it can't look there is nothing new to say.
    if (known) findWorkspace(id).catch(() => {});
  }, [id, known]);
  const line = LINES[state];
  if (!known || line === undefined) return null;
  const look = async () => {
    const found = await findWorkspace(id);
    if (found === "there") announce("The folder is back.");
    if (found === "gone") throw new Refusal("It still isn't there.");
    if (found === "unknown")
      throw new Refusal(
        "Goober can't tell right now. If the folder is on another drive, attach it first.",
      );
  };
  return (
    <div className="card" data-workspace={state}>
      <p className="workspace-line" role="status">
        {line} {/* Talking to agents needs no folder. */}
        {project === "open"
          ? "You can go on with its sessions, and start new ones."
          : "Its sessions stay."}
      </p>
      {state === "missing" && (
        <Button busy={busy} onClick={() => void run(look)}>
          Look again
        </Button>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
