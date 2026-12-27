// What work can begin with, besides a conversation: a coding tool that this Mac
// has, or a terminal. It is for somebody without an agent too.

import type { Project, WorkspaceState } from "@goober/protocol";
import { useId, useMemo } from "react";
import { placeOf } from "../nav/places.ts";
import { Button, ButtonLink } from "../settings/parts/parts.tsx";
import { useTools } from "../tools/found.ts";
import { TOOL_NAMES } from "../tools/names.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { shortcutOf, signsOf } from "../workarea/keys.ts";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { installed } from "../workspaces/then-open.tsx";
import { startWork } from "../workspaces/when-ready.ts";

/** Nothing can start without the folder, and the card below says how to get it. */
const NO_FOLDER: ReadonlySet<WorkspaceState> = new Set([
  "missing",
  "removing",
  "trashed",
  "forgotten",
]);

export function StartWith({ project }: { project: Project }) {
  const { id, workspace } = project;
  const area = useMemo(() => areaOf({ new: id }), [id]);
  const tools = installed(useTools());
  const heading = useId();
  if (NO_FOLDER.has(workspace.state)) return null;
  return (
    // biome-ignore lint/a11y/useSemanticElements: these are buttons, and no fields.
    <div className="start-with" role="group" aria-labelledby={heading}>
      <h3 id={heading}>Start with</h3>
      <div className="buttons">
        {tools.map((tool) => (
          <Button key={tool} onClick={() => void startWork(area, id, tool)}>
            <KindIcon kind="coding_run" />
            {TOOL_NAMES[tool]}
          </Button>
        ))}
        <Button
          aria-keyshortcuts={shortcutOf("new_terminal")}
          onClick={() => void startWork(area, id, "terminal")}
        >
          <KindIcon kind="terminal" />
          Terminal
          <span className="start-with-keys" aria-hidden="true">
            {signsOf("new_terminal")}
          </span>
        </Button>
        {tools.length === 0 && (
          <ButtonLink weight="quiet" href={placeOf.tools}>
            Set up a coding tool
          </ButtonLink>
        )}
      </div>
    </div>
  );
}
