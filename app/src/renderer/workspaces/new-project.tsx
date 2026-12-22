// Making a project: in a workspace of its own from a repository, or in a folder
// that is there already. Beside the form is what Goober will make, and it
// follows what is typed. The name comes from the repository or the folder, and
// nothing else does: a setup is only ever what the user has written.

import type { ChatChannel, CreateProject, Setup } from "@goober/protocol";
import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  FolderPath,
  marked,
  plainName,
  written,
} from "../identifiers/names.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import { explain, explainCode, Refusal } from "../nav/data/problems.ts";
import { createChannel, createProject, useAll } from "../nav/data/workspace.ts";
import { FolderIcon } from "../nav/icons.tsx";
import { goTo, placeOf } from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { BackLink, useWayBack } from "../nav/way-back.tsx";
import { CreateForm, type Problems } from "../settings/parts/form.tsx";
import {
  announce,
  focusAfterOpening,
  toast,
} from "../settings/parts/messages.ts";
import {
  Button,
  Choice,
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
  readRefs,
  readRoot,
  saveSetup,
  useAttempts,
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
import { branchName, folderName, freeName } from "./slug.ts";
import { BranchTrack } from "./track.tsx";
import { NOT_A_SANDBOX, NOT_ISOLATED, shortRef } from "./words.ts";
import "./workspaces.css";

const TITLE = "New project";
const NO_BASE = "Choose what the branch starts from.";

/** `from` is where somebody was sent from, to go on there once it is made. */
export function NewProject({
  channel: wanted,
  from,
}: {
  channel: string;
  from: readonly string[];
}) {
  const way = useWayBack(from);
  return (
    <>
      <Trail parts={[{ name: TITLE }]} />
      <Page
        title={TITLE}
        lead="What you want to talk about with your agents."
        before={<BackLink way={way} />}
      >
        <ProjectForm
          channel={wanted}
          cancel={way?.href ?? placeOf.home}
          done={(id, name) => {
            // The page shows how a copy is made and set up. In a folder that is
            // there already the first session can begin.
            const isBeingMade = useAttempts.getState()[id] !== undefined;
            if (way === undefined)
              return goTo(
                isBeingMade ? placeOf.projectPage(id) : placeOf.project(id),
              );
            // The screen that they go back to shows it to everybody else.
            announce(`${name} is made.`);
            goTo(way.href);
          }}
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

/** For the first channel of somebody who has none. They can change it. */
const FIRST_CHANNEL = "Work";

/** The form without a page around it. `done` gets the id of the project. */
export function ProjectForm({
  channel: wanted,
  cancel,
  done,
}: {
  /** The channel that is chosen at first, if it is there. */
  channel?: string;
  /** The way out that makes nothing. */
  cancel: string;
  done: (project: string, name: string) => void;
}) {
  const channels = [...useAll("channels").values()].filter(
    ({ archived }) => !archived,
  );
  const agents = useAll("agents");
  const repositories = [...useRepositories().values()].filter(
    ({ removed }) => !removed,
  );
  const [kind, setKind] = useState<Kind>("repository");
  const [chosenChannel, setChannel] = useState(wanted);
  const [chosenRepository, setRepository] = useState<string>();
  const [name, setName] = useState<string>();
  const [newChannel, setNewChannel] = useState(FIRST_CHANNEL);
  const channel =
    channels.find(({ id }) => id === chosenChannel) ?? channels[0];
  const repository =
    repositories.find(({ id }) => id === chosenRepository) ?? repositories[0];
  const common: Common = {
    name,
    setName,
    channel: channel?.id,
    channels,
    setChannel,
    newChannel,
    setNewChannel,
    async channelId() {
      if (channel) return channel.id;
      // Everybody, as in the form for a channel. If the project can't be made
      // after this, the channel is there and is the one that is chosen.
      const everybody = [...agents.values()].filter((it) => !it.archived);
      return createChannel({
        name: newChannel,
        purpose: "",
        agents: everybody.map(({ id }) => id),
      });
    },
    cancel,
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
        <First>
          <p>
            Goober makes a separate copy from a git repository on this Mac, and
            your own checkout stays as it is. Choose the folder of the
            repository. If yours isn't in git, choose "A folder" above.
          </p>
          <AddRepository weight="main" done={setRepository} />
        </First>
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

/** There is nothing to fill in before there is a repository. */
function First({ children }: { children: ReactNode }) {
  const place = useRef<HTMLDivElement>(null);
  useEffect(() => {
    focusAfterOpening(
      place.current?.querySelector<HTMLElement>("button"),
      () => document.activeElement?.matches("input[type=radio]") === true,
    );
  }, []);
  return (
    <div className="nothing" ref={place}>
      {children}
    </div>
  );
}

interface Common {
  /** Undefined until the user has typed one. */
  name: string | undefined;
  setName: (name: string) => void;
  /** Undefined when there is none yet. */
  channel: string | undefined;
  channels: readonly ChatChannel[];
  setChannel: (id: string) => void;
  newChannel: string;
  setNewChannel: (name: string) => void;
  /** The one that is chosen, or a new one. */
  channelId: () => Promise<string>;
  cancel: string;
  done: (project: string, name: string) => void;
}

type ProblemOf = (field: string) => string | undefined;

/** What both forms can say about their name and channel by themselves. */
const checkBoth = (
  { channel, newChannel }: Common,
  name: string,
): Problems => ({
  ...(name.trim() === "" && { name: explainCode("name_empty") }),
  ...(channel === undefined &&
    newChannel.trim() === "" && { channel: explainCode("name_empty") }),
});

// This is called and not drawn as a component: the form has to hear about every
// field that says its own problem while it draws the fields.
function nameAndChannel(
  common: Common,
  name: string,
  problem: ProblemOf,
  note: string,
  /** What is wrong with the name, before anything is sent. */
  wrong?: string,
) {
  // The branch is named after it, so that is what has to change for both.
  const refused = [problem("name"), problem("branch")].find(Boolean);
  const about = problem("channel_id") ?? problem("channel");
  return (
    <div className="two">
      <TextField
        label="Project name"
        value={name}
        onText={common.setName}
        note={note}
        problem={wrong ?? refused}
      />
      {common.channel === undefined ? (
        <TextField
          label="Channel"
          value={common.newChannel}
          onText={common.setNewChannel}
          note="A group for projects. Goober makes it too."
          problem={about}
        />
      ) : (
        <Choice
          label="Channel"
          value={common.channel}
          options={common.channels.map(({ id, name }) => [id, plainName(name)])}
          onChoose={common.setChannel}
          problem={about}
        />
      )}
    </div>
  );
}

const nameOfFolder = (path: string): string =>
  path.split("/").findLast((part) => part !== "") ?? "";

function InFolder(common: Common) {
  const [path, setPath] = useState<string>();
  const name = common.name ?? (path === undefined ? "" : nameOfFolder(path));
  const dialog = useAction();
  const place = useRef<HTMLDivElement>(null);
  const choose = () =>
    dialog.run(async () => {
      const path = await window.goober.chooseFolder();
      // Closed without a choice, so the one from before still counts.
      if (path === null) return;
      setPath(path);
      // What comes next.
      requestAnimationFrame(() =>
        place.current?.querySelector<HTMLElement>(".two input")?.focus(),
      );
    });
  const create = async () => {
    if (path === undefined) return;
    const project = await createProject({
      name,
      channel_id: await common.channelId(),
      workspace: { kind: "folder", path },
    });
    common.done(project, name.trim());
  };
  return (
    <div className="making" ref={place}>
      <CreateForm
        title={TITLE}
        action="Create project"
        create={create}
        check={() => {
          const both = checkBoth(common, name);
          if (path !== undefined) return both;
          const first = { path: "Choose a folder first." };
          // The name comes with it, unless the user has typed one.
          return common.name === undefined
            ? { ...first, ...(both.channel && { channel: both.channel }) }
            : { ...first, ...both };
        }}
        cancel={{ href: common.cancel }}
        fields={(problem) => {
          const about = problem("path") ?? dialog.problem;
          return (
            <>
              <fieldset className="plain">
                <legend className="label">Folder</legend>
                <div className="folder-choice">
                  <Button
                    busy={dialog.busy}
                    data-first=""
                    data-invalid={about !== undefined || undefined}
                    onClick={() => void choose()}
                  >
                    <FolderIcon />
                    {path === undefined ? "Choose folder" : "Choose another"}
                  </Button>
                </div>
                {about !== undefined && <Problem>{about}</Problem>}
              </fieldset>
              {nameAndChannel(
                common,
                name,
                problem,
                "Shown in the sidebar. The folder keeps its name.",
              )}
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

  const group = folderName(written(repository.name));
  const isTaken = (folder: string | undefined) =>
    folder !== undefined &&
    [...projects.values()].some(
      ({ workspace: { repository_id, path, state } }) =>
        repository_id === id &&
        state !== "forgotten" &&
        written(path).endsWith(`/${group}/${folder}`),
    );
  const hasBranch = (folder: string | undefined) =>
    folder !== undefined &&
    known?.names.includes(`refs/heads/${branchName(folder)}`) === true;
  const name =
    common.name ??
    freeName(written(repository.name), (name) => {
      const folder = folderName(name);
      return !isTaken(folder) && !hasBranch(folder);
    });

  const folder = folderName(name);
  const branch = folder ? branchName(folder) : undefined;
  const path =
    root.state === "answered" && group && folder
      ? `${root.value.path}/${group}/${folder}`
      : undefined;
  const wrong =
    name.trim() !== "" && folder === undefined
      ? explainCode("workspace_name_invalid")
      : isTaken(folder)
        ? `${plainName(repository.name)} already has a project with this name. It may be closed.`
        : hasBranch(folder)
          ? `${plainName(repository.name)} already has a branch ${branch}. Pick another name.`
          : undefined;

  const check = (): Problems => ({
    ...checkBoth(common, name),
    ...(wrong !== undefined && { name: wrong }),
    // A large repository takes a moment, and whoever is faster has done nothing
    // wrong.
    ...(base === "" && refs.state !== "asking" && { base_ref: NO_BASE }),
  });
  const create = async () => {
    if (now === undefined || stored === undefined)
      throw new Refusal("Goober is still asking for the setup. Try again.");
    const shown = { command: now.command, files: filesIn(now.files) };
    if (typed !== undefined && !sameSetup(typed, stored)) {
      await saveSetup(id, shown);
    } else {
      // What runs is what the engine has, so it has to be what is shown.
      await checkSetup(id, shown);
    }
    setTyped(undefined);
    const setup = hasCommand ? run : "skip";
    const base_ref = base || ((await readRefs(id)).suggested ?? "");
    if (base_ref === "") throw new Refusal(NO_BASE, "base_ref");
    const params: CreateProject = {
      name,
      channel_id: await common.channelId(),
      workspace: { kind: "worktree", repository_id: id, base_ref, setup },
    };
    setMaking(true);
    try {
      const project = await createProject(params);
      noteAttempt(project, setup);
      // Whoever has gone somewhere else stays there.
      if (there.current) common.done(project, name.trim());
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
        title={TITLE}
        action="Create project"
        create={create}
        check={check}
        cancel={{ href: common.cancel }}
        fields={(problem) => (
          <>
            <div className="repository-choice">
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
            {nameAndChannel(
              common,
              name,
              problem,
              branch === undefined
                ? "The branch and the folder are named after it."
                : `${common.name === undefined ? "From the repository. " : ""}Branch ${branch}`,
              wrong,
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
              <SetupBox
                repository={repository}
                base={base}
                stored={stored}
                now={now}
                type={type}
                run={run}
                setRun={setRun}
                command={problem("setup_command")}
                files={problem("copy_files")}
              />
            )}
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

/** So much of a command can be read in the line that it is folded into. */
const ONE_LINE = 60;

/**
 * Folded, because most people need none. What will run is always in view: a
 * command that doesn't fit into the line is shown with the fields around it.
 */
function SetupBox({
  repository,
  base,
  stored,
  now,
  type,
  run,
  setRun,
  command: wrongCommand,
  files: wrongFiles,
}: {
  repository: RepositoryEntry;
  base: string;
  stored: SetupText | undefined;
  now: SetupText;
  type: (change: Partial<SetupText>) => void;
  run: Setup;
  setRun: (run: Setup) => void;
  /** What is wrong with each of them. */
  command: string | undefined;
  files: string | undefined;
}) {
  const before = stored?.command.trim() ?? "";
  const isLong = before.length > ONE_LINE || before.includes("\n");
  const [open, setOpen] = useState(isLong);
  const isOpen = open || wrongCommand !== undefined || wrongFiles !== undefined;
  const command = now.command.trim();
  const files = filesIn(now.files);
  const does = [
    command !== "" &&
      `${run === "skip" ? "Doesn't run" : "Runs"} ${marked(command)}`,
    files.length > 0 && `copies ${files.map(marked).join(", ")}`,
  ].filter((each) => each !== false);
  const said =
    does.length === 0
      ? "A command to run in the new copy, and files to bring along. Most projects start without."
      : `${does.join(" and ").replace(/^c/, "C")}. You wrote this for ${plainName(repository.name)}.`;
  return (
    <details
      className="setup-box"
      open={isOpen}
      onToggle={({ currentTarget }) => setOpen(currentTarget.open)}
    >
      <summary>
        <span className="about">
          <span className="about-name">Setup (optional)</span>
          {!isOpen && <span className="note">{said}</span>}
        </span>
      </summary>
      <div className="setup-inside">
        <div className="setup-head">
          <p className="note">
            Saved for {plainName(repository.name)}, so you only write this once.
          </p>
          {command !== "" && <RunChoice value={run} onChoose={setRun} />}
        </div>
        <CommandField
          label={
            run === "skip" && command !== ""
              ? "Saved, and not run this time"
              : `Run this on ${base === "" ? "the new branch" : marked(shortRef(base))}`
          }
          value={now.command}
          onText={(command) => type({ command })}
          problem={wrongCommand}
        />
        <FilesField
          repository={repository.id}
          value={now.files}
          onText={(files) => type({ files })}
          problem={wrongFiles}
        />
      </div>
    </details>
  );
}
