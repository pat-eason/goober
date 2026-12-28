// Whether git could never make the folder of a project. The state of a workspace
// only says that the folder isn't there, or isn't done. Why is in its log, so
// whoever tells the user about it asks for that.

import type { Project, SetupFailure, WorkspaceState } from "@goober/protocol";
import { useEffect, useState } from "react";
import { useEngineStatus } from "../shell/engine.ts";
import { readSetupLog } from "./data.ts";

interface Known {
  /** Undefined until the engine has said it. */
  unmade: boolean | undefined;
  failure: SetupFailure | null;
}

const ASKING: Known = { unmade: undefined, failure: null };
const MADE: Known = { unmade: false, failure: null };

const CAN_BE: readonly WorkspaceState[] = ["missing", "setup_failed"];

export function useUnmade(workspace: Project["workspace"]): Known {
  const [said, setSaid] = useState<Known & { of: Project["workspace"] }>();
  const connected = useEngineStatus().state === "connected";
  const asks =
    workspace.kind === "worktree" && CAN_BE.includes(workspace.state);
  useEffect(() => {
    if (!asks || !connected) return;
    let wanted = true;
    readSetupLog(workspace.id, 0)
      .then(({ unmade, failure }) => ({ unmade, failure }))
      // Then it is like any other whose folder isn't there.
      .catch(() => MADE)
      .then((known) => {
        if (wanted) setSaid({ ...known, of: workspace });
      });
    return () => {
      wanted = false;
    };
  }, [asks, connected, workspace]);
  if (!asks) return MADE;
  // What was true of another state says nothing about this one.
  const isOld =
    said?.of.id !== workspace.id || said.of.state !== workspace.state;
  return said === undefined || isOld ? ASKING : said;
}

/** What another name for the branch can help against. */
const ABOUT_NAME: readonly string[] = [
  "branch_exists",
  "branch_blocked",
  "branch_checked_out",
  "branch_invalid",
  "branch_not_made",
  "branch_not_followed",
  "name_characters",
  "text_too_long",
];

export const isAboutName = (code: string | undefined): boolean =>
  code !== undefined && ABOUT_NAME.includes(code);
