// Which project the user looks for files in: the one they are in, or were in last.
// Every copy of a repository has the same files, so its own come first. The engine
// reads their names when the search opens, because until then nobody may have
// looked at this project at all.

import type { Project } from "@goober/protocol";
import { useEffect, useEffectEvent, useState } from "react";
import { written } from "../identifiers/names.tsx";
import { call, useEngineStatus } from "../shell/engine.ts";

export interface FilesNear {
  /** The name of the project. */
  name: string;
  /** Whether their names are still being read. */
  isReading: boolean;
  /** Why they can't be. */
  error?: unknown;
}

/** `heard` is called when files can be found that could not be before. */
export function useFilesNear(
  project: Project | undefined,
  heard: () => void,
): FilesNear | undefined {
  const connected = useEngineStatus().state === "connected";
  const workspace = project?.workspace.id;
  const [read, setRead] = useState<{ of: string; error?: unknown }>();
  const tell = useEffectEvent(heard);
  useEffect(() => {
    if (!connected || workspace === undefined) return;
    let wanted = true;
    call("search.add_files", { workspace_id: workspace }).then(
      () => {
        if (!wanted) return;
        setRead({ of: workspace });
        tell();
      },
      (error) => wanted && setRead({ of: workspace, error }),
    );
    return () => {
      wanted = false;
    };
  }, [connected, workspace]);
  if (project === undefined) return undefined;
  const isRead = read !== undefined && read.of === workspace;
  return {
    name: written(project.name),
    isReading: connected && !isRead,
    ...(isRead && read.error !== undefined && { error: read.error }),
  };
}
