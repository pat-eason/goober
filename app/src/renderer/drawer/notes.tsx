// What the drawer says where it has no list to show, or none that is as new as it
// looks.

import type { ProjectFolder } from "@goober/protocol";
import { type ReactNode, useEffect } from "react";
import { explain, hasCode } from "../nav/data/problems.ts";
import { findWorkspace } from "../nav/data/workspace.ts";
import { Button } from "../settings/parts/parts.tsx";
import type { Seen } from "./data/look.ts";
import { type OpenFolder, useIsLate } from "./data/open.ts";

/** In the middle of what would have been a list. */
export const Nothing = ({
  title,
  children,
}: {
  title: string;
  children?: ReactNode;
}) => (
  <div className="drawer-nothing">
    <p className="drawer-nothing-title">{title}</p>
    {children}
  </div>
);

/** With these the folder is as it was. It only took too long, or nobody asked. */
const LATER = [
  "diff_timeout",
  "files_timeout",
  "not_connected",
  "connection_lost",
  "too_many_requests",
];
/** With these it may be gone, and the engine hasn't looked for it yet. */
const GONE = ["folder_changed", "workspace_missing"];

/** The last answer, as long as it is worth showing. */
export const goodIn = <T,>({ answer, problem }: Seen<T>): T | undefined =>
  problem === undefined || LATER.some((code) => hasCode(problem, code))
    ? answer
    : undefined;

/** Why there is nothing to see, or only something old. */
export function Trouble({
  folder: { id, kind },
  problem,
  isOld,
  again,
}: {
  folder: ProjectFolder;
  problem: unknown;
  /** What was seen last is still on display. */
  isOld: boolean;
  again: () => void;
}) {
  const isGone = GONE.some((code) => hasCode(problem, code));
  useEffect(() => {
    // Then the whole drawer says it, with what the user can do.
    if (isGone && kind === "project") findWorkspace(id).catch(() => {});
  }, [id, kind, isGone]);
  return (
    <div className="drawer-note" role="status">
      <p>
        {explain(problem)}
        {isOld && " Below is how it was before."}
      </p>
      <Button onClick={again}>Try again</Button>
    </div>
  );
}

/** Only after a while, because it can take a moment and nothing is wrong. */
export function NotWatching({ folder }: { folder: OpenFolder }) {
  const isLate = useIsLate(folder);
  if (!isLate) return null;
  return (
    <div className="drawer-note drawer-note-quiet" role="status">
      <p>Not watching this folder yet. Trying again.</p>
      <Button
        weight="quiet"
        onClick={() => {
          folder.watch.tryNow();
          folder.refresh();
        }}
      >
        Try now
      </Button>
    </div>
  );
}
