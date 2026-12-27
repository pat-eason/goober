// What the page of a project says when git could not make its folder, although
// somebody is at work in it already: why, in our words and in those of git, and
// one button that tries it again as it was asked for.

import type { Project, Setup } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import {
  Button,
  Problem,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { EngineError } from "../shell/engine.ts";
import { useRefs } from "./base-field.tsx";
import { newBranchProblem } from "./branch-part.tsx";
import { Command } from "./command.tsx";
import {
  checkSetup,
  noteAttempt,
  recoverWorkspace,
  useAttempts,
  useRepository,
} from "./data.ts";
import { explainFailure } from "./failure.ts";
import { ForgetButton } from "./forget-button.tsx";
import { Panel } from "./panel.tsx";
import { RemoveButton } from "./remove-dialog.tsx";
import { RunChoice } from "./run-choice.tsx";
import { useSetup } from "./setup-editor.tsx";
import { LogView, type SetupOutput } from "./setup-log.tsx";
import { isAboutName } from "./unmade.ts";
import { useWaitingWork } from "./when-ready.ts";
import { CAN_TALK, UNMADE } from "./words.ts";

const list = new Intl.ListFormat("en");

const safeLine = ({ state }: Project): string =>
  state === "open" ? `${UNMADE.safe} ${CAN_TALK}` : UNMADE.safe;

/** There is no folder. */
export function Unmade({
  project,
  output,
}: {
  project: Project;
  output: SetupOutput;
}) {
  const { id, workspace } = project;
  const { failure } = output;
  const was = written(workspace.branch);
  const repository = useRepository(workspace.repository_id);
  const setup = useSetup(workspace.repository_id ?? undefined);
  const [run, setRun] = useState<Setup>(
    useAttempts.getState()[id] === "skip" ? "skip" : "run",
  );
  const waiting = useWaitingWork(id);
  const [refused, setRefused] = useState<string>();
  const isNamed = isAboutName(refused) || isAboutName(failure?.code);
  const { answer: refs } = useRefs(
    isNamed ? (workspace.repository_id ?? undefined) : undefined,
  );
  const [typed, setTyped] = useState(was);
  const other = typed.trim();
  const wrong = other === was ? undefined : newBranchProblem(other, refs)?.says;
  const field = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const there = useRef(false);
  useEffect(() => {
    there.current = true;
    return () => {
      there.current = false;
    };
  }, []);
  const { busy, problem, run: act } = useAction();
  const hasCommand = setup !== undefined && setup.command !== "";
  const removed = repository?.removed === true;

  const tryAgain = async () => {
    if (setup === undefined || workspace.repository_id === null) return;
    const page = location.hash;
    const how = hasCommand ? run : "skip";
    try {
      // The command stands above the button, and that one runs or none.
      await checkSetup(workspace.repository_id, setup);
      await recoverWorkspace(project, how, other === was ? undefined : other);
    } catch (error) {
      noteAttempt(id, run);
      if (there.current) {
        const code = error instanceof EngineError ? error.code : undefined;
        setRefused(code);
        if (isAboutName(code))
          requestAnimationFrame(() => field.current?.focus());
        throw error;
      }
      // Git has tried, and this page says anew what came of it.
      if (location.hash !== page)
        toast({
          text: `The workspace of ${plainName(project.name)} still isn't there. ${explain(error)}`,
        });
    }
  };

  return (
    <Panel state="missing" title={UNMADE.title} line={safeLine(project)} alert>
      <Problem>
        {problem ?? (failure ? explainFailure(failure) : UNMADE.unknown)}
      </Problem>
      {(output.text ?? "").trim() !== "" && (
        <div className="git-said">
          <h3>{UNMADE.said}</h3>
          <LogView output={output} running={false} label={UNMADE.said} />
        </div>
      )}
      {removed ? (
        <p>
          Its repository isn't in Goober any more, so there is nothing to make
          it from.
        </p>
      ) : (
        <>
          {isNamed ? (
            <div className="code-field">
              <TextField
                label="Branch"
                value={typed}
                onText={setTyped}
                inputRef={field}
                problem={wrong}
                note="Another name makes a new branch, from where this one was to start."
              />
            </div>
          ) : (
            <p>
              Goober starts from the same place again, on the branch{" "}
              <bdi className="path">{marked(was)}</bdi>.
            </p>
          )}
          {setup !== undefined && setup.files.length > 0 && (
            <p className="note">
              It gets these files from your checkout:{" "}
              {list.format(setup.files.map(marked))}.
            </p>
          )}
          {hasCommand && (
            <section className="setup-box" aria-label="Setup">
              <div className="setup-head">
                <p>Once it's there, run this in it</p>
                <RunChoice value={run} onChoose={setRun} />
              </div>
              <Command of={setup.command} label="Setup command" />
            </section>
          )}
        </>
      )}
      {waiting && !removed && (
        <p className="note">
          {waiting.name} {waiting.many ? "start" : "starts"} when it's done.
        </p>
      )}
      <div className="buttons">
        {!removed && (
          <Button
            weight="main"
            busy={busy || setup === undefined}
            onClick={() =>
              wrong === undefined ? void act(tryAgain) : field.current?.focus()
            }
          >
            {UNMADE.again}
          </Button>
        )}
        <ForgetButton project={project} unmade />
      </div>
    </Panel>
  );
}

/**
 * Git has begun with the folder, and something is in it. Nobody can tell whose
 * that is, so it goes to the Trash like any other and is never just deleted.
 */
export function HalfMade({
  project,
  output: { failure, problem },
}: {
  project: Project;
  output: SetupOutput;
}) {
  return (
    <Panel
      state="setup_failed"
      title={UNMADE.half}
      line={safeLine(project)}
      alert
    >
      {failure && <Problem>{explainFailure(failure)}</Problem>}
      {!failure && problem !== undefined && <Problem>{problem}</Problem>}
      {/* This one says it itself. */}
      {failure?.code !== "workspace_incomplete" && <p>{UNMADE.trash}</p>}
      <RemoveButton
        project={project}
        around={(button) => <div className="buttons">{button}</div>}
      />
    </Panel>
  );
}
