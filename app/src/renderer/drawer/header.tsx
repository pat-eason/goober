// What is on display in the drawer: the branch and the folder of the project, and
// that its sessions have them together.

import type { Project, ProjectFolder } from "@goober/protocol";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { FolderIcon } from "../nav/icons.tsx";
import { BranchIcon } from "../threads/names.tsx";
import { Cut } from "./cut.tsx";
import { aboutShared, FOLDER_ONLY, sharedBy } from "./words.ts";

/** Enough for the name of the folder itself, which comes last in a path. */
const PATH_TAIL = 22;

export function Header({
  project,
  folder: { branch, path },
  session,
}: {
  project: Project;
  folder: ProjectFolder;
  /** The one on display. It counts, also when it is closed. */
  session: string;
}) {
  const sessions = [...useAll("sessions").values()].filter(
    ({ id, project_id, state }) =>
      project_id === project.id && (state === "open" || id === session),
  );
  const shared = sharedBy(sessions.length);
  return (
    <div className="drawer-about">
      <p className="drawer-line">
        {branch === null ? <FolderIcon /> : <BranchIcon />}
        {branch === null ? (
          <span className="drawer-main">{FOLDER_ONLY}</span>
        ) : (
          <span className="drawer-main code">
            <span className="unseen">Branch </span>
            {branch === "purged" ? (
              "Deleted, so nobody knows it"
            ) : (
              <Cut of={branch.text} spoken />
            )}
          </span>
        )}
        {shared !== undefined && (
          <span
            className="drawer-shared"
            title={aboutShared(plainName(project.name))}
          >
            {shared}
          </span>
        )}
      </p>
      <p className="drawer-line soft">
        <span className="drawer-project">
          <Name of={project.name} />
        </span>
        {path !== "purged" && (
          <>
            {" in "}
            <span className="drawer-main code">
              <Cut of={written(path)} tail={PATH_TAIL} spoken />
            </span>
          </>
        )}
      </p>
    </div>
  );
}
