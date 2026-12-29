// What work can begin with, besides a conversation: a coding tool that this Mac
// has, or a terminal. It is for somebody without an agent too. And whoever has opened
// the branch of a colleague begins with what is in it.

import type { Project } from "@goober/protocol";
import { useId } from "react";
import { placeOf } from "../nav/places.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { ChangesIcon } from "../shell/icons.tsx";
import { useTools } from "../tools/found.ts";
import { TOOL_NAMES } from "../tools/names.ts";
import { useOverview } from "../work/data.ts";
import { goToDrawer, goToFind, openDrawerIn } from "../work/go.ts";
import { changedFiles } from "../work/words.ts";
import { useKeys } from "../workarea/keyboard.ts";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { installed } from "../workspaces/then-open.tsx";
import type { Work } from "../workspaces/when-ready.ts";
import { NO_FOLDER } from "./begin.ts";
import { startHere } from "./start-in.ts";

/** What has changed in its folder. Undefined when that is nothing, or not known. */
function useChanges(project: string) {
  const item = useOverview()?.items.find((it) => it.project_id === project);
  return item?.changes.state === "read" && item.changes.files > 0
    ? item.changes
    : undefined;
}

export function StartWith({ project }: { project: Project }) {
  const { id, workspace } = project;
  const tools = installed(useTools());
  const heading = useId();
  const { problem, run } = useAction("Not started.");
  const changes = useChanges(id);
  // As in a session, where the drawer has them.
  useKeys(
    {
      drawer: () => goToDrawer(id, changes ? "changes" : "files"),
      find_in_files: () => goToFind(id),
    },
    false,
  );
  // The card below says how to get it.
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
        {changes && (
          <Button onClick={() => void run(() => openDrawerIn(id, "changes"))}>
            <ChangesIcon />
            {changedFiles(changes.files, changes.is_all)}
          </Button>
        )}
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
