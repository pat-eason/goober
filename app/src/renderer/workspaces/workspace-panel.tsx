// What is going on with the folder of a project, at the top of its page: being
// made, set up, failed, gone, or in the Trash. First what is safe, and then only
// what can work from there. Nothing at all when the folder is ready.

import type { Project, WorkspaceState } from "@goober/protocol";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { marked, plainName, written } from "../identifiers/names.tsx";
import { explainCode } from "../nav/data/problems.ts";
import { placeOf } from "../nav/places.ts";
import { Confirm } from "../settings/parts/confirm.tsx";
import { keepFocus } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import {
  cancelSetup,
  checkSetup,
  forgetWorkspace,
  noteAttempt,
  restoreFromTrash,
  retrySetup,
  useAttempts,
  useRepository,
} from "./data.ts";
import { useFolder } from "./folder-line.tsx";
import { OutcomeNote, tell } from "./outcomes.tsx";
import { SetupProgress } from "./progress.tsx";
import { RecoverDialog } from "./recover-dialog.tsx";
import { SetupEditor } from "./setup-editor.tsx";
import { useSetupLog } from "./setup-log.tsx";
import "./workspaces.css";

export function WorkspacePanel({ project }: { project: Project }) {
  const { id, workspace } = project;
  const { known, line, look } = useFolder(project);
  const attempt = useAttempts((all) => all[id]);
  useForgottenWhenLeft(project);
  const { state } = workspace;
  if (!known) return <OutcomeNote project={project} />;
  return (
    <>
      <OutcomeNote project={project} />
      {(state === "creating" ||
        state === "setup_running" ||
        state === "setup_failed" ||
        (state === "ready" && attempt !== undefined)) && (
        <SettingUp project={project} line={line} />
      )}
      {state === "missing" && (
        <Missing project={project} line={line} look={look} />
      )}
      {state === "trashed" && <InTrash project={project} line={line} />}
      {(state === "removing" || state === "forgotten") && (
        <Panel state={state} line={line} />
      )}
    </>
  );
}

/**
 * A setup that was followed here stays on the screen after its end, so that a
 * fast one can be read as well. When the user comes back later, it is over.
 */
function useForgottenWhenLeft({ id, workspace: { state } }: Project): void {
  const ready = useRef(false);
  const there = useRef(false);
  useEffect(() => {
    ready.current = state === "ready";
    if (state === "setup_running" && !(id in useAttempts.getState()))
      noteAttempt(id, "unknown");
  }, [id, state]);
  useEffect(() => {
    there.current = true;
    return () => {
      there.current = false;
      // React can take it away and put it back at once.
      setTimeout(() => {
        if (!there.current && ready.current) noteAttempt(id, undefined);
      });
    };
  }, [id]);
}

function Panel({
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

function SettingUp({
  project,
  line,
}: {
  project: Project;
  line: string | undefined;
}) {
  const { id, workspace } = project;
  const { state } = workspace;
  const output = useSetupLog(workspace);
  const stop = useAction();
  const progress = <SetupProgress project={project} output={output} />;
  if (state === "ready")
    return (
      <Panel
        state={state}
        title="The workspace is ready"
        line="Everything you do here stays on its own branch."
      >
        {progress}
        <div className="buttons">
          <ButtonLink href={placeOf.newSession(id)}>Start a session</ButtonLink>
          <Button
            weight="quiet"
            onClick={() => {
              noteAttempt(id, undefined);
              keepFocus();
            }}
          >
            Hide this
          </Button>
        </div>
      </Panel>
    );
  if (state === "setup_failed")
    return (
      <Failed project={project} line={line} output={output}>
        {progress}
      </Failed>
    );
  return (
    <Panel
      state={state}
      title="Setting up the workspace"
      line={`${line} You can leave this page. It carries on.`}
    >
      {progress}
      {state === "setup_running" && (
        <div className="buttons">
          <Button
            busy={stop.busy}
            onClick={() => void stop.run(() => cancelSetup(workspace.id))}
          >
            Stop setup
          </Button>
        </div>
      )}
      {stop.problem !== undefined && <Problem>{stop.problem}</Problem>}
    </Panel>
  );
}

/** A setup can't be tried again in a folder that git didn't finish. */
const NOT_AGAIN = ["workspace_incomplete", "workspace_missing"];

function Failed({
  project,
  line,
  output: { failure, problem },
  children,
}: {
  project: Project;
  line: string | undefined;
  output: ReturnType<typeof useSetupLog>;
  children: ReactNode;
}) {
  const repository = useRepository(project.workspace.repository_id);
  const [editing, setEditing] = useState(false);
  const { busy, problem: refused, run } = useAction();
  const stopped = failure?.code === "setup_cancelled";
  const again = !NOT_AGAIN.includes(failure?.code ?? "");
  const removed = repository?.removed === true;
  const open = project.state === "open";
  const file =
    failure?.file == null
      ? undefined
      : repository?.setup?.files[failure.file - 1];
  const tryAgain = async () => {
    // The command stands above the button, and that one runs or none.
    if (repository?.setup) await checkSetup(repository.id, repository.setup);
    await retrySetup(project, "run", repository?.setup?.id);
  };
  return (
    <Panel
      state="setup_failed"
      title={stopped ? "Setup stopped" : "Setup didn't finish"}
      line={`${line} The folder and its branch are there, and nothing was lost. Terminals and coding sessions wait until the setup works, or until you go on without it.`}
      alert
    >
      {failure && (
        <Problem>
          {failure.file !== null &&
            `File ${failure.file} of the list${file === undefined ? "" : `, ${marked(file)}`}: `}
          {explainCode(failure.code)}
          {failure.code === "setup_command_failed" &&
            (failure.exit_code === null
              ? " A signal ended it."
              : ` It ended with code ${failure.exit_code}.`)}
        </Problem>
      )}
      {!failure && problem !== undefined && <Problem>{problem}</Problem>}
      {children}
      {removed ? (
        <p>
          Its repository isn't in Goober any more, and the setup went with it,
          so it can't be tried again.
        </p>
      ) : editing && repository ? (
        <div className="setup-box">
          <p className="note">
            Shared by every project from {plainName(repository.name)}.
          </p>
          <SetupEditor id={repository.id} saved={() => setEditing(false)} />
          <div className="buttons">
            <Button weight="quiet" onClick={() => setEditing(false)}>
              Back
            </Button>
          </div>
        </div>
      ) : (
        again &&
        open && (
          <div className="buttons">
            <Button busy={busy} onClick={() => void run(tryAgain)}>
              Try again
            </Button>
            <Button onClick={() => setEditing(true)}>Change the setup</Button>
            {/* The files are copied without the command as well. */}
            {failure?.file == null && (
              <Button
                weight="quiet"
                busy={busy}
                onClick={() => void run(() => retrySetup(project, "skip"))}
              >
                Use it anyway
              </Button>
            )}
          </div>
        )
      )}
      {refused !== undefined && <Problem>{refused}</Problem>}
    </Panel>
  );
}

function Missing({
  project,
  line,
  look,
}: {
  project: Project;
  line: string | undefined;
  look: () => Promise<void>;
}) {
  const { busy, problem, run } = useAction();
  const worktree = project.workspace.kind === "worktree";
  return (
    <Panel
      state="missing"
      title="The folder isn't there"
      line={`${line} Something outside of Goober may have moved or deleted it.${
        worktree
          ? " Everything that was committed is safe in your repository."
          : ""
      }`}
      alert
    >
      <ul className="fixes">
        <li className="fix">
          <p className="about-name">You moved it</p>
          <p className="note">
            Put it back where it was. Then Goober takes it just as it is.
          </p>
          <Button busy={busy} onClick={() => void run(look)}>
            Look again
          </Button>
        </li>
        {worktree && (
          <li className="fix">
            <p className="about-name">It is gone</p>
            <p className="note">
              Goober can make it again from its branch, without what wasn't
              committed.
            </p>
            <RecoverButton project={project} />
          </li>
        )}
        <li className="fix">
          <p className="about-name">You don't need it</p>
          <p className="note">
            The project closes, and its sessions stay to read.
            {worktree && " The branch stays in your repository."}
          </p>
          <ForgetButton project={project} />
        </li>
      </ul>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Panel>
  );
}

function InTrash({
  project,
  line,
}: {
  project: Project;
  line: string | undefined;
}) {
  const { id, workspace } = project;
  const { busy, problem, run } = useAction();
  const putBack = async () => {
    const how = await restoreFromTrash(workspace.id);
    tell(id, {
      did: "recovered",
      how,
      branch: written(workspace.branch),
    });
  };
  return (
    <Panel
      state="trashed"
      title="In the Trash"
      line={`${line} The branch is still in your repository. As long as you don't empty the Trash, everything in the folder can come back as it was.`}
    >
      <div className="buttons">
        <Button weight="main" busy={busy} onClick={() => void run(putBack)}>
          Put it back
        </Button>
        <RecoverButton project={project} />
        <ForgetButton project={project} />
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Panel>
  );
}

function RecoverButton({ project }: { project: Project }) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Button onClick={() => setAsking(true)}>Recover</Button>
      {asking && (
        <RecoverDialog project={project} closed={() => setAsking(false)} />
      )}
    </>
  );
}

export function ForgetButton({ project }: { project: Project }) {
  const { id, name, workspace } = project;
  const [asking, setAsking] = useState(false);
  const worktree = workspace.kind === "worktree";
  return (
    <>
      <Button weight="quiet" onClick={() => setAsking(true)}>
        Forget it
      </Button>
      {asking && (
        <Confirm
          title={`Forget the folder of ${plainName(name)}?`}
          action="Forget it"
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
            {worktree && (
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
