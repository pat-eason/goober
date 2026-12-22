// Getting a workspace back. The engine looks itself whether the folder is there
// again, so there is one question for both, and it says what each would mean.

import type { Project, Setup } from "@goober/protocol";
import { useState } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { Refusal } from "../nav/data/problems.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { Command } from "./command.tsx";
import { checkSetup, recoverWorkspace } from "./data.ts";
import { Dialog } from "./dialog.tsx";
import { tell } from "./outcomes.tsx";
import { RunChoice } from "./run-choice.tsx";
import { useSetup } from "./setup-editor.tsx";
import { FOLDER, NOT_STAGED } from "./words.ts";

const list = new Intl.ListFormat("en");

export function RecoverDialog({
  project,
  closed,
}: {
  project: Project;
  closed: () => void;
}) {
  const { id, name, workspace } = project;
  const branch = written(workspace.branch);
  const setup = useSetup(workspace.repository_id ?? undefined);
  const [run, setRun] = useState<Setup>("run");
  const { busy, problem, run: act } = useAction();
  const hasCommand = setup !== undefined && setup.command !== "";
  const recover = async () => {
    if (setup === undefined || workspace.repository_id === null)
      throw new Refusal("Goober is still asking for the setup. Try again.");
    await checkSetup(workspace.repository_id, setup);
    const how = await recoverWorkspace(project, hasCommand ? run : "skip");
    tell(id, { did: "recovered", how, branch });
  };
  return (
    <Dialog title={`${FOLDER.rebuild} ${plainName(name)}?`} closed={closed}>
      {(close) => (
        <>
          <dl className="ways">
            <dt>If you have put the folder back</dt>
            <dd>
              Goober takes it as it is, with your changes and your ignored
              files. {NOT_STAGED}
            </dd>
            <dt>If it isn't there</dt>
            <dd>
              Goober makes a new one from the branch{" "}
              <bdi className="path">{marked(branch)}</bdi>, with everything that
              is committed there. Changes that weren't committed, new files that
              git didn't know, and ignored files can't come back this way.
              {workspace.state === "trashed" &&
                " The old folder then stays in the Trash, and Goober can't put it back any more."}
            </dd>
          </dl>
          {setup !== undefined && setup.files.length > 0 && (
            <p className="note">
              A new folder gets these files from your checkout again:{" "}
              {list.format(setup.files.map(marked))}.
            </p>
          )}
          {hasCommand && (
            <section className="setup-box" aria-label="Setup of a new folder">
              <div className="setup-head">
                <p>
                  In a new folder, run this on{" "}
                  <bdi className="path">{marked(branch)}</bdi>
                </p>
                <RunChoice value={run} onChoose={setRun} />
              </div>
              <Command of={setup.command} label="Setup command" />
            </section>
          )}
          {problem !== undefined && <Problem>{problem}</Problem>}
          <div className="buttons">
            <Button
              weight="main"
              busy={busy}
              onClick={async () => {
                if (await act(recover)) close();
              }}
            >
              {FOLDER.rebuild}
            </Button>
            <Button weight="quiet" onClick={close}>
              Not now
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}
