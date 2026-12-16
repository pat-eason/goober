// What the settings of a project say about its folder: the setup, which it
// shares with every project from the same repository, and the way to the Trash.

import type { Project } from "@goober/protocol";
import { plainName } from "../identifiers/names.tsx";
import { About, Row, Section } from "../settings/parts/parts.tsx";
import { useRepository } from "./data.ts";
import { canGo } from "./details.tsx";
import { RemoveButton } from "./remove-dialog.tsx";
import { SetupEditor } from "./setup-editor.tsx";
import "./workspaces.css";

export function WorkspaceSetup({ project }: { project: Project }) {
  const repository = useRepository(project.workspace.repository_id);
  if (repository === undefined) return null;
  return (
    <Section
      title="Workspace setup"
      note={
        repository.removed
          ? "The repository of this project isn't in Goober any more, and its setup went with it."
          : `Shared by every project from ${plainName(repository.name)}. A change counts the next time a setup runs.`
      }
    >
      {!repository.removed && <SetupEditor id={repository.id} />}
    </Section>
  );
}

export function RemoveRow({ project }: { project: Project }) {
  if (!canGo(project)) return null;
  const worktree = project.workspace.kind === "worktree";
  return (
    <Row end={<RemoveButton project={project} />}>
      <About
        name={
          worktree ? "Move the workspace to the Trash" : "Let go of the folder"
        }
        note={
          worktree
            ? "Nothing is deleted. The branch and every session stay, and you can put it back."
            : "Every file stays as it is. Only Goober's link to the folder goes, and the project closes."
        }
      />
    </Row>
  );
}
