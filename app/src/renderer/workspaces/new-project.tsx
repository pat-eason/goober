// Making a project: in a workspace of its own from a repository, or in a folder
// that is there already. Beside the form is what Goober will make, and it
// follows what is typed.

import type { ChatChannel, CreateProject, Setup } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import {
  FolderPath,
  marked,
  plainName,
  written,
} from "../identifiers/names.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import { explain, explainCode, Refusal } from "../nav/data/problems.ts";
import { createProject, useAll } from "../nav/data/workspace.ts";
import { FolderIcon } from "../nav/icons.tsx";
import { goTo, placeOf } from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { CreateForm } from "../settings/parts/form.tsx";
import { toast } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  Choice,
  Empty,
  Page,
  Problem,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { AddRepository } from "./add-repository.tsx";
import { BaseField, useRefs } from "./base-field.tsx";
import {
  checkSetup,
  noteAttempt,
  type RepositoryEntry,
  readRoot,
  saveSetup,
  useRepositories,
} from "./data.ts";
import { RunChoice } from "./run-choice.tsx";
import { useSetup } from "./setup-editor.tsx";
import {
  CommandField,
  FilesField,
  filesIn,
  type SetupText,
  sameSetup,
  setupText,
} from "./setup-fields.tsx";
import { branchName, folderName } from "./slug.ts";
import { BranchTrack } from "./track.tsx";
import { NOT_A_SANDBOX, NOT_ISOLATED, shortRef } from "./words.ts";
import "./workspaces.css";

export function NewProject({ channel: wanted }: { channel: string }) {
  return (
    <>
      <Trail parts={[{ name: "New project" }]} />
      <Page title="New project">
        <ProjectForm
          channel={wanted}
          done={(id) => goTo(placeOf.project(id))}
        />
      </Page>
    </>
  );
}

type Kind = "repository" | "folder";

const KINDS = [
  ["repository", "A repository", "Its own copy on its own branch"],
  ["folder", "A folder", "Works in the folder you pick"],
] as const;

/** The form without a page around it. `done` gets the id of the project. */
export function ProjectForm({
  channel: wanted,
  done,
}: {
  /** The channel that is chosen at first, if it is there. */
  channel?: string;
  done: (project: string) => void;
}) {
  const channels = [...useAll("channels").values()].filter(
    ({ archived }) => !archived,
  );
  const repositories = [...useRepositories().values()].filter(
    ({ removed }) => !removed,
  );
  const [kind, setKind] = useState<Kind>("repository");
  const [chosenChannel, setChannel] = useState(wanted);
  const [chosenRepository, setRepository] = useState<string>();
  const [name, setName] = useState("");
  const [purpose, setPurpose] = useState("");
  const channel =
    channels.find(({ id }) => id === chosenChannel) ?? channels[0];
  const repository =
    repositories.find(({ id }) => id === chosenRepository) ?? repositories[0];
  if (channel === undefined)
    return (
      <Empty>
        <p>A project belongs to a channel, and there is none yet.</p>
        <ButtonLink weight="main" href={placeOf.newChannel}>
          New channel
        </ButtonLink>
      </Empty>
    );
  const common = {
    texts: { name, purpose, channel_id: channel.id },
    channels,
    setName,
    setPurpose,
    setChannel,
    done,
  };
  return (
    <div className="stack">
      <fieldset className="plain kinds">
        <legend className="unseen">Work in</legend>
        {KINDS.map(([id, label, note]) => (
          <label key={id} className="kind">
            <input
              type="radio"
              name="kind"
              checked={kind === id}
              onChange={() => setKind(id)}
            />
            <span className="about">
              <span className="about-name">{label}</span>
              <span className="note">{note}</span>
            </span>
          </label>
        ))}
      </fieldset>
      {kind === "folder" ? (
        <InFolder {...common} />
      ) : repository === undefined ? (
        <Empty>
          <p>
            Goober makes a separate copy from a git repository on this Mac, and
            your own checkout stays as it is. Choose the folder of the
            repository.
          </p>
          <AddRepository weight="main" done={setRepository} />
        </Empty>
      ) : (
        // Another repository has other branches and another setup.
        <FromRepository
          key={repository.id}
          {...common}
          repository={repository}
          repositories={repositories}
          setRepository={setRepository}
        />
      )}
    </div>
  );
}

interface Common {
  texts: { name: string; purpose: string; channel_id: string };
  channels: readonly ChatChannel[];
  setName: (name: string) => void;
  setPurpose: (purpose: string) => void;
  setChannel: (id: string) => void;
  done: (project: string) => void;
}

type ProblemOf = (field: string) => string | undefined;

function NameAndChannel({
  texts,
  channels,
  setName,
  setChannel,
  problem,
  note,
  wrong,
}: Common & {
  problem: ProblemOf;
  note: string;
  /** What is wrong with the name, before anything is sent. */
  wrong?: string | undefined;
}) {
  return (
    <div className="two">
      <TextField
        label="Name"
        value={texts.name}
        onText={setName}
        note={note}
        problem={wrong ?? problem("name")}
      />
      <Choice
        label="Channel"
        value={texts.channel_id}
        options={channels.map(({ id, name }) => [id, plainName(name)])}
        onChoose={setChannel}
        problem={problem("channel_id")}
      />
    </div>
  );
}

const Purpose = ({
  texts,
  setPurpose,
  problem,
}: Common & { problem: ProblemOf }) => (
  <TextField
    label="What it's for. Agents here read this."
    lines={2}
    value={texts.purpose}
    onText={setPurpose}
    problem={problem("purpose")}
  />
);

function InFolder(common: Common) {
  const [path, setPath] = useState<string>();
  const dialog = useAction();
  const choose = () =>
    dialog.run(async () => {
      const path = await window.goober.chooseFolder();
      // Closed without a choice, so the one from before still counts.
      if (path !== null) setPath(path);
    });
  const create = async () => {
    if (path === undefined) throw new Refusal("Choose a folder first.", "path");
    const workspace = { kind: "folder", path } as const;
    common.done(await createProject({ ...common.texts, workspace }));
  };
  return (
    <div className="making">
      <CreateForm
        action="Create project"
        create={create}
        fields={(problem) => {
          const about = problem("path") ?? dialog.problem;
          return (
            <>
              <fieldset className="plain">
                <legend className="label">Folder</legend>
                <div className="folder-choice">
                  <Button
                    busy={dialog.busy}
                    data-invalid={about !== undefined || undefined}
                    onClick={() => void choose()}
                  >
                    <FolderIcon />
                    {path === undefined ? "Choose folder" : "Choose another"}
                  </Button>
                </div>
                {about !== undefined && <Problem>{about}</Problem>}
              </fieldset>
              <NameAndChannel
                {...common}
                problem={problem}
                note="Shown in the sidebar. The folder keeps its name."
              />
              <Purpose {...common} problem={problem} />
            </>
          );
        }}
      />
      <aside className="made" aria-label="What Goober will use">
        <h2>What Goober will use</h2>
        {path === undefined ? (
          <p className="note">The folder you choose.</p>
        ) : (
          <dl className="facts">
            <dt>Folder</dt>
            <dd>
              <FolderPath of={{ text: path }} />
            </dd>
          </dl>
        )}
        <p className="note">{NOT_ISOLATED}</p>
      </aside>
    </div>
  );
}

function FromRepository({
  repository,
  repositories,
  setRepository,
  ...common
}: Common & {
  repository: RepositoryEntry;
  repositories: readonly RepositoryEntry[];
  setRepository: (id: string) => void;
}) {
  const { id } = repository;
  const { name } = common.texts;
  const { answer: refs } = useRefs(id);
  const { answer: root } = useAnswer(readRoot);
  const setup = useSetup(id);
  const projects = useAll("projects");
  const [chosen, setBase] = useState<string>();
  const [typed, setTyped] = useState<SetupText>();
  const [run, setRun] = useState<Setup>("run");
  /** The engine answers once git is done, which takes long in a large one. */
  const [making, setMaking] = useState(false);
  const there = useRef(false);
  useEffect(() => {
    there.current = true;
    return () => {
      there.current = false;
    };
  }, []);

  const known = refs.state === "answered" ? refs.value : undefined;
  const base =
    chosen ??
    (written(repository.default_base_ref) || (known?.suggested ?? ""));
  const stored = setup && setupText(setup);
  const now = typed ?? stored;
  const type = (change: Partial<SetupText>) =>
    now && setTyped({ ...now, ...change });
  const hasCommand = now !== undefined && now.command.trim() !== "";

  const folder = folderName(name);
  const branch = folder ? branchName(folder) : undefined;
  const group = folderName(written(repository.name));
  const path =
    root.state === "answered" && group && folder
      ? `${root.value.path}/${group}/${folder}`
      : undefined;
  const taken =
    folder !== undefined &&
    [...projects.values()].some(
      ({ workspace: { repository_id, path, state } }) =>
        repository_id === id &&
        state !== "forgotten" &&
        written(path).endsWith(`/${group}/${folder}`),
    );
  const branchTaken =
    branch !== undefined && known?.names.includes(`refs/heads/${branch}`);
  const wrong =
    name.trim() !== "" && folder === undefined
      ? explainCode("workspace_name_invalid")
      : taken
        ? `${plainName(repository.name)} already has a project with this name. It may be closed.`
        : branchTaken
          ? `${plainName(repository.name)} already has a branch ${branch}. Pick another name.`
          : undefined;

  const create = async () => {
    if (now === undefined || stored === undefined)
      throw new Refusal("Goober is still asking for the setup. Try again.");
    if (base === "")
      throw new Refusal(
        refs.state === "asking"
          ? "Goober is still looking at the repository. Try again in a moment."
          : "Choose what the branch starts from.",
        "base_ref",
      );
    const shown = { command: now.command, files: filesIn(now.files) };
    if (typed !== undefined && !sameSetup(typed, stored)) {
      await saveSetup(id, shown);
    } else {
      // What runs is what the engine has, so it has to be what is shown.
      await checkSetup(id, shown);
    }
    setTyped(undefined);
    const setup = hasCommand ? run : "skip";
    const params: CreateProject = {
      ...common.texts,
      workspace: { kind: "worktree", repository_id: id, base_ref: base, setup },
    };
    setMaking(true);
    try {
      const project = await createProject(params);
      noteAttempt(project, setup);
      // Whoever has gone somewhere else stays there.
      if (there.current) common.done(project);
      else toast({ text: `Goober has made ${name.trim()}.` });
    } catch (error) {
      if (!there.current)
        toast({ text: `${name.trim()} was not made. ${explain(error)}` });
      throw error;
    } finally {
      setMaking(false);
    }
  };

  return (
    <div className="making">
      <CreateForm
        action="Create project"
        create={create}
        fields={(problem) => (
          <>
            <div className="code-field">
              <Choice
                label="Repository"
                value={id}
                options={repositories.map(({ id, name, main_path }) => [
                  id,
                  `${plainName(name)}, in ${marked(written(main_path))}`,
                ])}
                onChoose={setRepository}
                problem={problem("repository_id")}
              />
              <AddRepository
                label="Add another repository"
                weight="quiet"
                done={setRepository}
              />
            </div>
            <NameAndChannel
              {...common}
              problem={problem}
              wrong={wrong}
              note={
                branch === undefined
                  ? "The branch and the folder are named after it."
                  : `Branch ${branch}`
              }
            />
            {problem("branch") !== undefined && (
              <Problem>{problem("branch")}</Problem>
            )}
            <BaseField
              label="Start from"
              refs={refs}
              value={base}
              onChoose={setBase}
              problem={problem("base_ref")}
            />
            {now === undefined ? (
              <p className="note">Asking the engine for the setup.</p>
            ) : (
              <section className="setup-box" aria-labelledby="new-setup">
                <div className="setup-head">
                  <div>
                    <h2 id="new-setup">Set up the new copy</h2>
                    <p className="note">
                      Saved for {plainName(repository.name)}, so you only write
                      this once.
                    </p>
                  </div>
                  {hasCommand && <RunChoice value={run} onChoose={setRun} />}
                </div>
                <CommandField
                  label={
                    run === "skip" && hasCommand
                      ? "Saved, and not run this time"
                      : `Run this on ${base === "" ? "the new branch" : marked(shortRef(base))}`
                  }
                  value={now.command}
                  onText={(command) => type({ command })}
                  problem={problem("setup_command")}
                />
                <FilesField
                  repository={id}
                  value={now.files}
                  onText={(files) => type({ files })}
                  problem={problem("copy_files")}
                />
              </section>
            )}
            <Purpose {...common} problem={problem} />
          </>
        )}
      />
      <aside className="made" aria-label="What Goober will make">
        <h2>What Goober will make</h2>
        {making && (
          <p role="status">
            Goober is making the branch and its folder. You can leave this page.
            It carries on.
          </p>
        )}
        <BranchTrack
          from={base === "" ? undefined : shortRef(base)}
          branch={branch ?? branchName("…")}
        />
        <dl className="facts">
          <dt>Folder</dt>
          <dd>
            {root.state === "failed" ? (
              <Problem>{root.problem}</Problem>
            ) : path === undefined ? (
              <span className="note">
                Named after the project, in{" "}
                {root.state === "answered" ? (
                  <FolderPath of={{ text: root.value.path }} />
                ) : (
                  "the folder for workspaces"
                )}
              </span>
            ) : (
              <FolderPath of={{ text: path }} />
            )}
          </dd>
          <dt>Yours</dt>
          <dd>
            <FolderPath of={repository.main_path} /> stays exactly as it is
          </dd>
        </dl>
        <p className="note">{NOT_A_SANDBOX}</p>
      </aside>
    </div>
  );
}
