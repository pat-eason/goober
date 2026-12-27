// One line above the tabs while the folder of a project is still on its way: what
// goes on, what waits for it, and the way to its page, where the output of the
// setup is. Once the folder is there, nothing is left of it.

import type { Project, WorkspaceState } from "@goober/protocol";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { explainFailure } from "./failure.ts";
import { useUnmade } from "./unmade.ts";
import { forgetWork, useWaitingWork } from "./when-ready.ts";
import { SETUP } from "./words.ts";

interface Line {
  now: string;
  /** Why it is so, when that is short enough to stand here. */
  why?: string;
  /** The words of the link to the page of the project. */
  way: string;
  /** Nothing goes on before the user has done something. */
  halted?: boolean;
}

const LINES: Partial<Record<WorkspaceState, Line>> = {
  creating: { now: "Making the copy.", way: "Details" },
  setup_running: { now: "Setup is running.", way: "See the log" },
  setup_failed: {
    now: `${SETUP.failed}.`,
    way: "See what happened",
    halted: true,
  },
};

const WAY_OUT = "See what you can do";

/** What it says about the folder of this project, if there is something. */
function useLine({ id, workspace }: Project): Line | undefined {
  const { unmade, failure } = useUnmade(workspace);
  const isWaitedFor = useWaitingWork(id) !== undefined;
  const isGone = workspace.state === "missing";
  if (unmade === undefined) return undefined;
  if (unmade)
    return {
      now: isGone ? "The copy couldn't be made." : "The copy isn't finished.",
      ...(failure && { why: explainFailure(failure) }),
      way: WAY_OUT,
      halted: true,
    };
  // It was there, and has gone while something waited for it.
  if (isGone && isWaitedFor)
    return { now: "The folder is gone.", way: WAY_OUT, halted: true };
  return LINES[workspace.state];
}

/** Whether the line above the tabs says something about this project. */
export const useHasCopyLine = (project: Project): boolean =>
  useLine(project) !== undefined;

export function CopyLine({ project }: { project: Project }) {
  const { id, workspace } = project;
  const waiting = useWaitingWork(id);
  const line = useLine(project);
  if (line === undefined) return null;
  return (
    <div
      className="copy-line"
      data-workspace={workspace.state}
      data-halted={line.halted}
    >
      <p role="status">
        <span className="copy-line-now">{line.now}</span>
        {line.why !== undefined && ` ${line.why}`}
        {waiting && (
          <>
            {" "}
            {line.halted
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
