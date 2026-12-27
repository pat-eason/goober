// What work can begin with, besides a conversation: a coding tool that this Mac
// has, or a terminal. It is for somebody without an agent too.

import type { Project, WorkspaceState } from "@goober/protocol";
import { useId } from "react";
import { placeOf } from "../nav/places.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { useTools } from "../tools/found.ts";
import { TOOL_NAMES } from "../tools/names.ts";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { installed } from "../workspaces/then-open.tsx";
import type { Work } from "../workspaces/when-ready.ts";
import { startHere } from "./start-in.ts";

/** Nothing can start without the folder, and the card below says how to get it. */
const NO_FOLDER: ReadonlySet<WorkspaceState> = new Set([
  "missing",
  "removing",
  "trashed",
  "forgotten",
]);

export function StartWith({ project }: { project: Project }) {
  const { id, workspace } = project;
  const tools = installed(useTools());
  const heading = useId();
  const { problem, run } = useAction("Not started.");
  if (NO_FOLDER.has(workspace.state)) return null;
  // Two clicks are impatience, and mean one session.
  const start = (work: Work) => void run(() => startHere(id, work));
  return (
    // biome-ignore lint/a11y/useSemanticElements: these are buttons, and no fields.
    <div className="start-with" role="group" aria-labelledby={heading}>
      <h3 id={heading}>Start with</h3>
      <div className="buttons">
        {tools.map((tool) => (
          <Button key={tool} onClick={() => start(tool)}>
            <KindIcon kind="coding_run" />
            {TOOL_NAMES[tool]}
          </Button>
        ))}
        <Button onClick={() => start("terminal")}>
          <KindIcon kind="terminal" />
          Terminal
        </Button>
        {tools.length === 0 && (
          <ButtonLink weight="quiet" href={placeOf.tools}>
            Set up a coding tool
          </ButtonLink>
        )}
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
