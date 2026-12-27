// The frame of what the page of a project says about its folder.

import type { WorkspaceState } from "@goober/protocol";
import { type ReactNode, useId } from "react";

export function Panel({
  state,
  title,
  line,
  alert = false,
  children,
}: {
  state: WorkspaceState;
  title?: string;
  line: string | undefined;
  /** It stops the user from working here. */
  alert?: boolean;
  children?: ReactNode;
}) {
  const id = useId();
  return (
    <section
      className="workspace-panel"
      data-workspace={state}
      data-alert={alert || undefined}
      {...(title === undefined
        ? { "aria-label": "Workspace" }
        : { "aria-labelledby": id })}
    >
      {title !== undefined && <h2 id={id}>{title}</h2>}
      {line !== undefined && <p role="status">{line}</p>}
      {children}
    </section>
  );
}
