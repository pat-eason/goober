// Where the files of a project are, what that means, how the folder was set up,
// and the way to the Trash.

import type { Project } from "@goober/protocol";
import { useState } from "react";
import { FolderPath, marked, Name } from "../identifiers/names.tsx";
import { Button, Section } from "../settings/parts/parts.tsx";
import { Command } from "./command.tsx";
import { useAttempts, useRepository } from "./data.ts";
import { RemoveButton } from "./remove-dialog.tsx";
import { useSetup } from "./setup-editor.tsx";
import { LogView, useSetupLog } from "./setup-log.tsx";
import { BranchTrack } from "./track.tsx";
import { NOT_A_SANDBOX, NOT_ISOLATED } from "./words.ts";
import "./workspaces.css";

/** In these the folder is there, and nothing is being done with it. */
export const canGo = ({ workspace: { path, state } }: Project): boolean =>
  path !== "purged" && (state === "ready" || state === "setup_failed");

export function WorkspaceDetails({ project }: { project: Project }) {
  const { workspace } = project;
  const { kind, path, branch, state } = workspace;
  const repository = useRepository(workspace.repository_id);
  const worktree = kind === "worktree";
  const gone = ["missing", "trashed", "forgotten"].includes(state);
  // The panel at the top of the page has it then.
  const followed = useAttempts((all) => all[project.id]) !== undefined;
  return (
    <Section title="Workspace">
      {branch !== null && branch !== "purged" && (
        <BranchTrack branch={branch.text} gone={gone} />
      )}
      <dl className="facts">
        <dt>Folder</dt>
        <dd>
          <FolderPath of={path} />
        </dd>
        {branch !== null && (
          <>
            <dt>Branch</dt>
            <dd>
              <FolderPath of={branch} />
            </dd>
          </>
        )}
        {repository && (
          <>
            <dt>Repository</dt>
            <dd>
              {repository.removed ? (
                "Not in Goober any more"
              ) : (
                <>
                  <Name of={repository.name} />, in{" "}
                  <FolderPath of={repository.main_path} />
                </>
              )}
            </dd>
          </>
        )}
      </dl>
      {path !== "purged" && (
        <p className="note">{worktree ? NOT_A_SANDBOX : NOT_ISOLATED}</p>
      )}
      {state === "ready" && !followed && repository?.removed === false && (
        <SetupFacts project={project} repository={repository.id} />
      )}
      {canGo(project) && (
        <div className="buttons">
          <RemoveButton project={project} />
        </div>
      )}
    </Section>
  );
}

const list = new Intl.ListFormat("en");

function SetupFacts({
  project,
  repository,
}: {
  project: Project;
  repository: string;
}) {
  const setup = useSetup(repository);
  const [open, setOpen] = useState(false);
  if (setup === undefined) return null;
  const { command, files } = setup;
  return (
    <div className="stack setup-facts">
      <h3>Setup of this repository</h3>
      {command === "" ? (
        <p className="note">There is no command.</p>
      ) : (
        <Command of={command} label="Setup command" />
      )}
      {files.length > 0 && (
        <p className="note">Copies {list.format(files.map(marked))}.</p>
      )}
      <div className="buttons">
        <Button
          weight="quiet"
          aria-expanded={open}
          onClick={() => setOpen((open) => !open)}
        >
          {open ? "Hide the log" : "Show the log"}
        </Button>
      </div>
      {open && <Log project={project} />}
    </div>
  );
}

function Log({ project: { workspace } }: { project: Project }) {
  const output = useSetupLog(workspace.id, workspace.state);
  return <LogView output={output} running={false} />;
}
