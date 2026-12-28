// In place of the files while the folder isn't ready: what is going on with it, in
// the words that the page of the project has for it, and the way there. What can
// be done about it is on that page.

import type { Project, ProjectFolder } from "@goober/protocol";
import { useEffect } from "react";
import { findWorkspace } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { useLineFor } from "../workspaces/folder-line.tsx";

export function FolderState({
  project,
  folder,
}: {
  project: Project;
  folder: ProjectFolder;
}) {
  const { id, state } = folder;
  // Whoever has put it back comes from Finder. That it is there is an event.
  const isMissing = state === "missing";
  useEffect(() => {
    if (!isMissing) return;
    const look = () => void findWorkspace(id).catch(() => {});
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [id, isMissing]);
  const line = useLineFor(project, folder);
  return (
    <div className="drawer-nothing" data-workspace={state}>
      <p role="status">{line}</p>
      <ButtonLink href={placeOf.projectPage(project.id)}>
        See what you can do
      </ButtonLink>
    </div>
  );
}
