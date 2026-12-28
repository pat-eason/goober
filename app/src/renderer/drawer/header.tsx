// What is on display in the drawer: the branch of the project, and that its sessions
// have it together. The folder is in the tooltip, and on the page of the project.

import type { Project, ProjectFolder } from "@goober/protocol";
import { EditorButton } from "../editors/button.tsx";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { FolderIcon } from "../nav/icons.tsx";
import { CopyButton } from "../settings/parts/copy.tsx";
import { BranchIcon } from "../threads/names.tsx";
import { Cut } from "./cut.tsx";
import { aboutShared, FOLDER_ONLY, sharedBy } from "./words.ts";

/** Enough for the name of the folder itself, which comes last in a path. */
const PATH_TAIL = 22;

export function Header({
  project,
  folder: { id, branch, path },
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
  const where = path === "purged" ? undefined : marked(written(path));
  return (
    <div className="drawer-about">
      {branch === null ? <FolderIcon /> : <BranchIcon />}
      <span className="drawer-main code">
        {branch === null ? (
          <Cut of={written(path)} tail={PATH_TAIL} spoken />
        ) : (
          <>
            <span className="unseen">Branch </span>
            {branch === "purged" ? (
              "Deleted, so nobody knows it"
            ) : (
              <Cut of={branch.text} spoken more={where && `Folder: ${where}`} />
            )}
          </>
        )}
      </span>
      {branch !== null && branch !== "purged" && (
        <CopyButton
          label="Copy the name of the branch"
          what={() => {
            const text = marked(branch.text);
            return { text, named: text !== branch.text };
          }}
        />
      )}
      <EditorButton folder={id} />
      {branch === null && <span className="drawer-shared">{FOLDER_ONLY}</span>}
      {shared !== undefined && (
        <span
          className="drawer-shared"
          title={aboutShared(plainName(project.name))}
        >
          <span className="unseen">, shared by </span>
          {shared}
        </span>
      )}
    </div>
  );
}
