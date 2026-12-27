// One line above the tabs while the folder of a project is still on its way: what
// goes on, what waits for it, and the way to its page, where the output of the
// setup is. Once the folder is there, nothing is left of it.

import type { Project, WorkspaceState } from "@goober/protocol";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { forgetWork, useWaitingWork } from "./when-ready.ts";
import { SETUP } from "./words.ts";

const LINES: Partial<Record<WorkspaceState, { now: string; way: string }>> = {
  creating: { now: "Making the copy.", way: "Details" },
  setup_running: { now: "Setup is running.", way: "See the log" },
  setup_failed: { now: `${SETUP.failed}.`, way: "See what happened" },
};

/** Whether the line says something about a folder in this state. */
export const hasCopyLine = (state: WorkspaceState): boolean =>
  LINES[state] !== undefined;

export function CopyLine({ project }: { project: Project }) {
  const { id, workspace } = project;
  const waiting = useWaitingWork(id);
  const line = LINES[workspace.state];
  if (line === undefined) return null;
  const isHalted = workspace.state === "setup_failed";
  return (
    <div className="copy-line" data-workspace={workspace.state}>
      <p role="status">
        <span className="copy-line-now">{line.now}</span>
        {waiting && (
          <>
            {" "}
            {isHalted
              ? `${waiting.name} ${waiting.many ? "haven't" : "hasn't"} started.`
              : `${waiting.name} ${waiting.many ? "start" : "starts"} when it's done.`}
          </>
        )}
      </p>
      <a href={placeOf.projectPage(id)}>{line.way}</a>
      {waiting && (
        <Button
          weight="quiet"
          onClick={() => {
            forgetWork(id);
            announce(`${waiting.name} won't start.`);
          }}
        >
          {waiting.many ? "Don't start them" : "Don't start it"}
        </Button>
      )}
    </div>
  );
}
