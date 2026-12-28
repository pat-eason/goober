// Giving the folder of a project up. It asks, because there is no way back.

import type { Project } from "@goober/protocol";
import { useState } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { Confirm } from "../settings/parts/confirm.tsx";
import { Button } from "../settings/parts/parts.tsx";
import { forgetWorkspace } from "./data.ts";
import { tell } from "./outcomes.tsx";
import { FOLDER } from "./words.ts";

export function ForgetButton({
  project,
  unmade = false,
}: {
  project: Project;
  /** There never was a folder, and maybe no branch. */
  unmade?: boolean;
}) {
  const { id, name, workspace } = project;
  const [asking, setAsking] = useState(false);
  const hasBranch = workspace.kind === "worktree" && !unmade;
  return (
    <>
      <Button weight="quiet" onClick={() => setAsking(true)}>
        {FOLDER.forget}
      </Button>
      {asking && (
        <Confirm
          title={`Forget the folder of ${plainName(name)}?`}
          action={FOLDER.forget}
          run={async () => {
            const rescued = await forgetWorkspace(workspace.id);
            tell(id, { did: "forgotten", rescued });
          }}
          close={() => setAsking(false)}
        >
          <p>
            Goober lets go of the folder and closes the project. Nothing can
            start in it again, and there is no way back, except a new project.
          </p>
          <p>
            What stays: the project's sessions to read
            {hasBranch && (
              <>
                , and the branch{" "}
                <bdi className="path">{marked(written(workspace.branch))}</bdi>{" "}
                in your repository
              </>
            )}
            .
            {workspace.state === "trashed" &&
              " The folder stays in the Trash until you empty it, but Goober can't put it back any more."}
          </p>
        </Confirm>
      )}
    </>
  );
}
