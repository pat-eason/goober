// Making a project: in a workspace of its own from a repository, or in a folder
// that is there already. Beside the form is what Goober will make, and it
// follows what is typed. The name comes from what the user wants to do, if they have
// said that already, and else from the repository or the folder. Nothing else comes
// from there: a setup is only ever what the user has written.

import type {
  ChatChannel,
  NewWorkspace,
  Project,
  Setup,
} from "@goober/protocol";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { outbox, useDraft } from "../chat/data/talk.ts";
import { WhatIs } from "../guide/link.tsx";
import { NEW } from "../home/new-session.ts";
import {
  FolderPath,
  marked,
  plainName,
  written,
} from "../identifiers/names.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import {
  explain,
  explainCode,
  hasCode,
  Refusal,
} from "../nav/data/problems.ts";
import {
  createChannel,
  createProject,
  readAll,
  useAll,
} from "../nav/data/workspace.ts";
import { FolderIcon } from "../nav/icons.tsx";
import { goTo, HOME, placeOf } from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { BackLink, useWayBack } from "../nav/way-back.tsx";
import { ReadingChoice } from "../reading/ask.tsx";
import { beginSessionFor, draftOfNew } from "../session/begin.ts";
import { startThere } from "../session/start-in.ts";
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
import { ForWork } from "../setup/for-work.tsx";
import { areaOf } from "../workarea/data/areas.ts";
import { AddRepository } from "./add-repository.tsx";
import { useRefs } from "./base-field.tsx";
import { LOCAL, prefixOf } from "./branch.ts";
import {
  BranchPart,
  existingIn,
  existingProblem,
  GoToProject,
  newBranchProblem,
  useExisting,
  type Way,
} from "./branch-part.tsx";
import {
  checkSetup,
  fetchPullRequest,
  findPullRequest,
  noteAttempt,
  type RepositoryEntry,
  readRefs,
  readRoot,
  saveSetup,
  useRepositories,
} from "./data.ts";
import { keepHabit, useHabit } from "./habits.ts";
import {
  beginProject,
  type Draft,
  goAndStart,
  keepUnmade,
  takeUnmade,
} from "./making.ts";
import { type PullLink, pullLink } from "./pull-link.ts";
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
import { folderName, freeName, LONGEST_NAME, USUAL_PREFIX } from "./slug.ts";
import { type Then, ThenOpen, useThen } from "./then-open.tsx";
import { nameFromLink, pasteTicket } from "./ticket.ts";
import { BranchTrack } from "./track.tsx";
import { forgetWork } from "./when-ready.ts";
import { NOT_A_SANDBOX, NOT_ISOLATED, shortRef } from "./words.ts";
import { nameFromWork } from "./work-name.ts";
import "./workspaces.css";

const TITLE = "New project";
const NO_BASE = "Choose what the branch starts from.";

/** What somebody has said already by the way they came here. */
interface Wish {
  /** The one that is chosen at first. */
  repository?: string | undefined;
  /** They want to work with a coding tool. */
  withTool?: boolean | undefined;
}

/** `from` is where somebody was sent from, to go on there once it is made. */
export function NewProject({
  channel: wanted,
  from = [],
  repository,
  withTool,
}: {
  channel?: string;
  from?: readonly string[];
} & Wish) {
  const way = useWayBack(from);
  const written = useDraft(NEW);
  // They have said what they want in the box on Home, and this is for that.
  const isForWork =
    withTool === true || from[0] === HOME || from[1] === "new-session";
  return (
    <>
      <Trail parts={[{ name: TITLE }]} />
      <Page
        title={TITLE}
        // Whoever comes with their work reads what a project is beside its name.
        lead={isForWork ? undefined : "A piece of work with its own branch."}
        before={
          way ? (
            <BackLink way={way} />
          ) : (
            isForWork && (
              <p className="way-back-line">
                <ForWork />
              </p>
            )
          )
        }
      >
        <ProjectForm
          work={isForWork ? nameFromWork(written) : undefined}
          channel={wanted}
          repository={repository}
          withTool={withTool}
          cancel={way?.href ?? placeOf.home}
          isSent={way !== undefined}
          done={({ project: id, name, then, session }) => {
            if (way !== undefined) {
              // The screen that they go back to shows it to everybody else.
              announce(`${name} is made.`);
              goTo(way.href);
              return;
            }
            // The user is at work from here on. What needs the folder waits for
            // it there, and the screen says how that goes on.
            const address = placeOf.newIn(id);
            if (then === "talk") goTo(address);
            else if (session) void startThere(session, id, then);
            else void goAndStart(address, areaOf({ new: id }), id, then);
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

/** The first channel of somebody who has none. It comes without a question. */
const FIRST_CHANNEL = "Work";

/** What a project works on, when that isn't a new branch. */
interface Opening {
  /** The repository that this is about. */
  repository: string;
  way: Way;
  /** The name of a branch, or the link of a pull request. */
  typed: string;
  /** Where that pull request is, once a repository was found for it. */
  host?: string | undefined;
}

interface Made {
  /** Its id. */
  project: string;
  name: string;
  /** What should be open in it. */
  then: Then;
  /** The one for that, if it needs one. */
  session: string | undefined;
}

/** The form without a page around it. */
export function ProjectForm({
  work,
  channel: wanted,
  repository: wantedRepository,
  withTool = false,
  cancel,
  isSent = false,
  done,
}: {
  /** What it is called after what the user has written about it already. */
  work?: string | undefined;
  /** The channel that is chosen at first, if it is there. */
  channel?: string | undefined;
  /** The way out that makes nothing. */
  cancel: string;
  /** Somebody goes back to where they came from after this. */
  isSent?: boolean;
  done: (made: Made) => void;
} & Wish) {
  /** What could not be made a moment ago. */
  const [unmade] = useState(takeUnmade);
  const draft = unmade?.draft;
  const channels = [...useAll("channels").values()].filter(
    ({ archived }) => !archived,
  );
  const agents = useAll("agents");
  const repositories = [...useRepositories().values()].filter(
    ({ removed }) => !removed,
  );
  const [kind, setKind] = useState<Kind>("repository");
  const [chosenChannel, setChannel] = useState(draft?.channel ?? wanted);
  const [chosenRepository, setRepository] = useState(
    draft?.repository ?? wantedRepository,
  );
  const [name, setName] = useState(draft?.name);
  const [reads, setReads] = useState(draft?.reads ?? true);
  const channel =
    channels.find(({ id }) => id === chosenChannel) ?? channels[0];
  const repository =
    repositories.find(({ id }) => id === chosenRepository) ?? repositories[0];
  const [opening, setOpening] = useState<Opening | undefined>(
    draft?.existing === undefined
      ? undefined
      : {
          repository: draft.repository,
          way: "existing",
          typed: draft.existing,
        },
  );
  /** The pull request that is of none of the repositories here. */
  const [strange, setStrange] = useState<PullLink>();
  /** The link that was pasted last. */
  const link = useRef<string>(undefined);
  const onLink = async (text: string) => {
    const pull = pullLink(text);
    link.current = pull?.link;
    setStrange(undefined);
    if (pull === undefined) return;
    // It only helps. The name is there already, and the rest can be chosen.
    const found = await findPullRequest(pull.link).catch(() => null);
    if (found === null || link.current !== pull.link) return;
    if (found === undefined) {
      setStrange(pull);
      return;
    }
    setRepository(found.repository);
    setOpening({ ...found, way: "existing", typed: pull.link });
  };
  const choose = (id: string) => {
    setStrange(undefined);
    setRepository(id);
  };
  const common: Common = {
    name,
    setName,
    work,
    channel: channel?.id,
    channels,
    setChannel,
    reads,
    setReads,
    async channelId() {
      if (channel) return channel.id;
      // Everybody, as in the form for a channel. If the project can't be made
      // after this, the channel is there and is the one that is chosen.
      const everybody = [...agents.values()].filter((it) => !it.archived);
      return createChannel({
        name: FIRST_CHANNEL,
        purpose: "",
        agents: everybody.map(({ id }) => id),
      });
    },
    keep() {
      if (name === undefined) return;
      const rest = { base: undefined, branch: undefined, opens: undefined };
      const kept = { ...rest, name, reads, existing: undefined, message: "" };
      const at = { channel: channel?.id, repository: repository?.id ?? "" };
      keepUnmade({ ...kept, ...at }, undefined);
    },
    withTool,
    cancel,
    isSent,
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
            Which code is this about? Choose the folder of its git repository on
            this Mac. Goober makes a separate copy, and your own checkout stays
            as it is. If yours isn't in git, choose "A folder" above.
          </p>
          <AddRepository weight="main" done={setRepository} />
          <WhatIs idea="project" />
        </First>
      ) : (
        // Another repository has other branches and another setup.
        <FromRepository
          key={repository.id}
          {...common}
          repository={repository}
          repositories={repositories}
          setRepository={choose}
          added={(id) => {
            choose(id);
            // It may have been added for that.
            if (strange) void onLink(strange.link);
          }}
          opening={
            opening?.repository === repository.id
              ? opening
              : { repository: repository.id, way: "new", typed: "" }
          }
          setOpening={setOpening}
          onLink={(link) => void onLink(link)}
          strange={strange}
          unmade={repository.id === draft?.repository ? unmade : undefined}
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
  /** Before that, if they have said what it is for. */
  work: string | undefined;
  /** Undefined when there is none yet. */
  channel: string | undefined;
  channels: readonly ChatChannel[];
  setChannel: (id: string) => void;
  /** Whether its agents may read its files. */
  reads: boolean;
  setReads: (on: boolean) => void;
  /** The one that is chosen, or a new one. */
  channelId: () => Promise<string>;
  /** Whoever looks something up and comes back finds the name still there. */
  keep: () => void;
  withTool: boolean;
  cancel: string;
  isSent: boolean;
  done: (made: Made) => void;
}

type ProblemOf = (field: string) => string | undefined;

const NAME_IT =
  "A project is one piece of work, with one plan. Name it after what should come out.";
const OR_A_LINK = "Or paste the link of a ticket or a pull request.";
const WHERE =
  "Goober makes a folder and a branch for this project. Your own checkout stays as it is.";
/** The same where the branch is there already. */
const WHERE_IT_IS =
  "Goober makes a folder for this project and opens the branch in it. Your own checkout stays as it is.";

function tooLong(name: string): string | undefined {
  const { length } = [...name.trim()];
  return length > LONGEST_NAME
    ? `A name can have ${LONGEST_NAME} characters, and this one has ${length}.`
    : undefined;
}

/** What both forms can say about their name by themselves. */
const checkName = (name: string): Problems => ({
  ...(name.trim() === "" && { name: explainCode("name_empty") }),
  ...(tooLong(name) && { name: tooLong(name) }),
});

// This is called and not drawn as a component: the form has to hear about every
// field that says its own problem while it draws the fields.
function nameAndChannel(
  common: Common,
  name: string,
  problem: ProblemOf,
  /** After what a project is. */
  note: string,
  /** What is wrong with the name, before anything is sent. */
  wrong?: string,
  /** The project that has it. */
  taken?: Project,
  /** Hears of a link that is pasted. */
  onLink?: (link: string) => void,
) {
  const refused = problem("name");
  const { channel, work } = common;
  // Without a channel there is no field for one, and the form says it at its end.
  const about = channel === undefined ? undefined : problem("channel_id");
  // Whoever has made one knows what it is, and has their own way to name it.
  const isTold = channel === undefined || work !== undefined;
  return (
    <div className={channel === undefined ? undefined : "two"}>
      <div className="code-field">
        <TextField
          label="Project name"
          value={name}
          onText={common.setName}
          onPaste={(event) => pasteTicket(event, onLink)}
          note={isTold ? `${NAME_IT} ${note}` : note}
          problem={wrong ?? tooLong(name) ?? refused}
        />
        {taken && <GoToProject project={taken} />}
        <WhatIs idea="project" leave={common.keep} />
      </div>
      {channel !== undefined && (
        <Choice
          label="Channel"
          value={channel}
          options={common.channels.map(({ id, name }) => [id, plainName(name)])}
          onChoose={common.setChannel}
          problem={about}
        />
      )}
    </div>
  );
}

/** Among what is made. A group for projects needs no question of its own. */
const FirstChannel = ({ channel }: Common) =>
  channel === undefined && (
    <>
      <dt>Channel</dt>
      <dd>{FIRST_CHANNEL}, a group for your projects</dd>
    </>
  );

const nameOfFolder = (path: string): string =>
  path.split("/").findLast((part) => part !== "") ?? "";

function InFolder(common: Common) {
  const [path, setPath] = useState<string>();
  const name =
    common.name ??
    common.work ??
    (path === undefined ? "" : nameOfFolder(path));
  const { offered, usual } = useThen(undefined, common.withTool);
  const [chosen, setThen] = useState<Then>();
  const then = chosen ?? usual;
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
        place.current?.querySelector<HTMLElement>(".code-field input")?.focus(),
      );
    });
  const create = async () => {
    if (path === undefined) return;
    const project = await createProject({
      name,
      channel_id: await common.channelId(),
      workspace: { kind: "folder", path },
      agent_reading: common.reads,
    });
    const session = common.isSent ? undefined : await sessionFor(project, then);
    common.done({ project, name: name.trim(), then, session });
  };
  return (
    <div className="making" ref={place}>
      <CreateForm
        title={TITLE}
        action="Create project"
        create={create}
        check={() => {
          if (path !== undefined) return checkName(name);
          const first = { path: "Choose a folder first." };
          // The name comes with it, unless the user has typed one.
          return common.name === undefined
            ? first
            : { ...first, ...checkName(name) };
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
              <ReadingChoice
                channel={common.channel}
                value={common.reads}
                onChoose={common.setReads}
              />
              {!common.isSent && (
                <ThenOpen
                  value={then}
                  offered={offered}
                  withTool={common.withTool}
                  onChoose={setThen}
                />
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
            <FirstChannel {...common} />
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
  added,
  opening,
  setOpening,
  onLink,
  strange,
  unmade,
  ...common
}: Common & {
  repository: RepositoryEntry;
  repositories: readonly RepositoryEntry[];
  setRepository: (id: string) => void;
  /** The same for one that wasn't in the list. */
  added: (id: string) => void;
  opening: Opening;
  setOpening: (opening: Opening) => void;
  onLink: (link: string) => void;
  strange: PullLink | undefined;
  /** What was typed the last time, and why nothing came of it. */
  unmade: ReturnType<typeof takeUnmade>;
}) {
  const { id } = repository;
  const { answer: refs, again } = useRefs(id);
  // Whoever comes back from a terminal may have fetched a branch there.
  useEffect(() => {
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [again]);
  const { answer: root } = useAnswer(readRoot);
  const setup = useSetup(id);
  const projects = useAll("projects");
  const habit = useHabit(id);
  const { offered, usual } = useThen(habit.opens, common.withTool);
  const draft = unmade?.draft;
  const [chosenThen, setThen] = useState(draft?.opens);
  const then = chosenThen ?? usual;
  const { way, typed: typedExisting } = opening;
  const setExisting = (typed: string) =>
    setOpening({ repository: id, way: "existing", typed });
  const [ownBranch, setBranch] = useState(draft?.branch);
  const existing = useExisting(typedExisting, id, refs);
  const [chosen, setBase] = useState(draft?.base);
  const [typed, setTyped] = useState<SetupText>();
  const [run, setRun] = useState<Setup>("run");
  /** The engine answers once git is done, which takes long in a large one. */
  const [making, setMaking] = useState(false);
  /** Before that, for a branch that isn't here yet. */
  const [getting, setGetting] = useState<PullLink>();
  const there = useRef(false);
  useEffect(() => {
    there.current = true;
    return () => {
      there.current = false;
    };
  }, []);

  const known = refs.state === "answered" ? refs.value : undefined;
  // The one of the last project may be gone since.
  const last =
    habit.base !== undefined &&
    (known?.truncated === true || known?.names.includes(habit.base) === true)
      ? habit.base
      : undefined;
  const base =
    chosen ??
    last ??
    (written(repository.default_base_ref) || (known?.suggested ?? ""));
  const stored = setup && setupText(setup);
  const now = typed ?? stored;
  const type = (change: Partial<SetupText>) =>
    now && setTyped({ ...now, ...change });
  const hasCommand = now !== undefined && now.command.trim() !== "";

  const group = folderName(written(repository.name));
  /** The project from here that has a folder with this name. */
  const takenBy = (folder: string | undefined) =>
    folder === undefined
      ? undefined
      : [...projects.values()].find(
          ({ workspace: { repository_id, path, state } }) =>
            repository_id === id &&
            state !== "forgotten" &&
            written(path).endsWith(`/${group}/${folder}`),
        );
  const prefix = habit.prefix ?? USUAL_PREFIX;
  const hasBranch = (folder: string | undefined) =>
    folder !== undefined &&
    known?.names.includes(`${LOCAL}${prefix}${folder}`) === true;
  // One that is there says best what the work is about.
  const suggestion =
    way === "existing" && existing.ref !== undefined
      ? existing.name.slice(existing.name.lastIndexOf("/") + 1)
      : (way === "existing" && nameFromLink(typedExisting)) ||
        common.work ||
        written(repository.name);
  const name =
    common.name ??
    freeName(suggestion, (name) => {
      const folder = folderName(name);
      return !takenBy(folder) && (way === "existing" || !hasBranch(folder));
    });

  const folder = folderName(name);
  // Git takes letters that a folder can't have here, so those stay as they are.
  const usualBranch =
    name.trim() === ""
      ? ""
      : `${prefix}${folder || name.trim().replace(/\s+/g, "-")}`;
  const branch = ownBranch ?? usualBranch;
  const path =
    root.state === "answered" && group && folder
      ? `${root.value.path}/${group}/${folder}`
      : undefined;
  const taken = takenBy(folder);
  const wrong =
    name.trim() !== "" && folder === undefined
      ? explainCode("workspace_name_invalid")
      : taken
        ? `${plainName(repository.name)} already has a project with this name.`
        : undefined;
  /** Nobody has typed a branch, so another name of the project changes it. */
  const isFollowing = way === "new" && ownBranch === undefined;

  const checkBranch = (): Problems => {
    if (way === "existing") {
      const says = existingProblem(typedExisting, existing, refs);
      return says === undefined ? {} : { existing_branch: says };
    }
    const wrong = newBranchProblem(branch.trim(), refs);
    return {
      ...(wrong && { branch: wrong.says }),
      // A large repository takes a moment, and whoever is faster has done
      // nothing wrong.
      ...(base === "" && refs.state !== "asking" && { base_ref: NO_BASE }),
    };
  };
  const check = (): Problems => ({
    ...checkName(name),
    ...(wrong !== undefined && { name: wrong }),
    // The name says it already, and the branch follows that.
    ...(name.trim() !== "" &&
      !(wrong !== undefined && isFollowing) &&
      checkBranch()),
  });
  /** Its name takes the place of the link, and is what the rest is about. */
  const branchOf = async (pull: PullLink): Promise<string> => {
    setGetting(pull);
    try {
      const full = await fetchPullRequest(id, pull.link, opening.host);
      const known = await readRefs(id);
      const typed = shortRef(full);
      const its = existingIn(typed, id, known, readAll("projects"));
      const refs = { state: "answered", value: known } as const;
      const problem = existingProblem(typed, its, refs);
      // It was named after the link, and stays that.
      common.setName(name);
      setExisting(typed);
      again();
      if (problem !== undefined) throw new Refusal(problem);
      return its.ref ?? full;
    } catch (error) {
      throw new Refusal(explain(error), "existing_branch");
    } finally {
      setGetting(undefined);
    }
  };
  const workspaceWith = async (
    setup: Setup,
    fetched: string | undefined,
  ): Promise<NewWorkspace> => {
    const all = { kind: "worktree", repository_id: id, setup } as const;
    if (way === "existing")
      return {
        ...all,
        existing_branch: fetched ?? existing.ref ?? typedExisting.trim(),
      };
    const base_ref = base || ((await readRefs(id)).suggested ?? "");
    if (base_ref === "") throw new Refusal(NO_BASE, "base_ref");
    return { ...all, base_ref, branch: branch.trim() };
  };
  /** The next project from here begins like this one. */
  const learn = () => {
    const isNew = way === "new";
    const isNamed = isNew && branch.trim() !== usualBranch;
    // The id of a commit is good for one project, and a branch for the next one.
    const isBased = isNew && chosen?.startsWith("refs/") === true;
    if (isNamed || isBased || chosenThen !== undefined)
      keepHabit(id, {
        ...(isNamed && { prefix: prefixOf(branch.trim()) }),
        ...(isBased && { base: chosen }),
        ...(chosenThen && { opens: chosenThen }),
      });
  };
  const create = async () => {
    if (now === undefined || stored === undefined)
      throw new Refusal("Goober is still asking for the setup. Try again.");
    const its = name.trim();
    try {
      await createWith(now, stored, its);
    } catch (error) {
      if (!there.current)
        toast({ text: `${its} was not made. ${explain(error)}` });
      throw error;
    } finally {
      setMaking(false);
    }
  };
  const createWith = async (now: SetupText, stored: SetupText, its: string) => {
    // First, because it takes the longest and most can go wrong with it.
    const fetched =
      way === "existing" && existing.pull !== undefined
        ? await branchOf(existing.pull)
        : undefined;
    const shown = { command: now.command, files: filesIn(now.files) };
    if (typed !== undefined && !sameSetup(typed, stored)) {
      await saveSetup(id, shown);
    } else {
      // What runs is what the engine has, so it has to be what is shown.
      await checkSetup(id, shown);
    }
    setTyped(undefined);
    const setup = hasCommand ? run : "skip";
    const workspace = await workspaceWith(setup, fetched);
    const channel_id = await common.channelId();
    setMaking(true);
    const { id: project, made } = await beginProject({
      name,
      channel_id,
      workspace,
      agent_reading: common.reads,
    });
    // Where they go back to, a project that may yet fail is of no use.
    if (common.isSent) await made;
    learn();
    noteAttempt(project, setup);
    // Whoever has gone somewhere else stays there.
    const isHere = there.current;
    if (draft?.message) outbox.addToDraft(draftOfNew(project), draft.message);
    const session =
      isHere && !common.isSent
        ? await sessionFor(project, then, made)
        : undefined;
    if (isHere) common.done({ project, name: its, then, session });
    const asked: Draft = {
      name: common.name,
      channel: channel_id,
      repository: id,
      base: chosen,
      branch: ownBranch,
      existing: way === "existing" ? typedExisting : undefined,
      opens: chosenThen,
      reads: common.reads,
      message: "",
    };
    made.then(
      () => {
        if (!isHere) tellMade(project, its);
      },
      (error) => takeBack({ project, name: its, session }, asked, error),
    );
  };

  return (
    <div className="making">
      <CreateForm
        title={TITLE}
        action="Create project"
        create={create}
        check={check}
        cancel={{ href: common.cancel }}
        wrong={unmade?.error}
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
                done={added}
              />
            </div>
            {nameAndChannel(
              common,
              name,
              problem,
              OR_A_LINK,
              wrong,
              taken,
              onLink,
            )}
            {strange !== undefined && (
              <p className="note" role="status">
                None of your repositories here is {strange.repository}. Add it,
                and Goober opens the branch of the pull request.
              </p>
            )}
            <BranchPart
              id={id}
              isQuiet={wrong !== undefined && isFollowing}
              repository={plainName(repository.name)}
              way={way}
              setWay={(way) => setOpening({ ...opening, way })}
              refs={refs}
              again={again}
              branch={branch}
              setBranch={setBranch}
              base={base}
              setBase={setBase}
              typed={typedExisting}
              setTyped={setExisting}
              onLink={onLink}
              host={opening.host}
              existing={existing}
              // Asked for here, for the form to hear who says it.
              problems={{
                branch: problem("branch"),
                base: problem("base_ref"),
                existing: problem("existing_branch"),
              }}
            />
            <ReadingChoice
              channel={common.channel}
              value={common.reads}
              onChoose={common.setReads}
            />
            {!common.isSent && (
              <ThenOpen
                value={then}
                offered={offered}
                withTool={common.withTool}
                onChoose={setThen}
              />
            )}
            {draft !== undefined && draft.message.trim() !== "" && (
              <p className="note">
                The message you had begun is kept. It is in the message box
                again once the project is there.
              </p>
            )}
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
        <p>{way === "new" ? WHERE : WHERE_IT_IS}</p>
        {getting !== undefined && (
          <p role="status">
            Goober is getting the branch of {getting.name}. You can leave this
            page. It carries on.
          </p>
        )}
        {making && (
          <p role="status">
            Goober is making the branch and its folder. You can leave this page.
            It carries on.
          </p>
        )}
        {way === "new" ? (
          <BranchTrack
            from={base === "" ? undefined : shortRef(base)}
            branch={branch || "…"}
          />
        ) : (
          <BranchTrack
            from={
              existing.ref?.startsWith(LOCAL) === false
                ? shortRef(existing.ref)
                : undefined
            }
            branch={existing.name || "…"}
          />
        )}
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
            <FolderPath of={repository.main_path} />
          </dd>
          <FirstChannel {...common} />
        </dl>
        <p className="note">{NOT_A_SANDBOX}</p>
      </aside>
    </div>
  );
}

/** For somebody who is somewhere else by then. */
function tellMade(project: string, name: string): void {
  const { state } = readAll("projects").get(project)?.workspace ?? {};
  // A session has begun in it, so it stays although git could not do its part.
  if (state === "missing" || state === "setup_failed")
    toast({
      text: `${name} is there, but its workspace isn't.`,
      link: { label: "See why", href: placeOf.projectPage(project) },
    });
  else toast({ text: `Goober has made ${name}.` });
}

/**
 * A coding tool or a terminal gets a session at once. Undefined when there is
 * none: for a conversation it comes with the first message.
 */
async function sessionFor(
  project: string,
  then: Then,
  made?: Promise<unknown>,
): Promise<string | undefined> {
  if (then === "talk") return undefined;
  try {
    return await beginSessionFor(project, then);
  } catch (error) {
    // Git was faster, and has failed. What it says is said in the form.
    if (hasCode(error, "project_not_found")) await made;
    // The project is there all the same, and the work can start in it.
    return undefined;
  }
}

/**
 * Git could not make the folder after all, and the engine has taken the project
 * back, with its session. Whoever is on their screen comes back to the form, with
 * what they typed. Everybody else finds that in the form when they open it.
 */
function takeBack(
  { project, name, session }: Omit<Made, "then">,
  draft: Draft,
  error: unknown,
): void {
  forgetWork(project);
  noteAttempt(project, undefined);
  const lines = [draftOfNew(project), ...(session ? [{ session }] : [])];
  const written = lines.map((line) => outbox.draft(line)).filter(Boolean);
  keepUnmade({ ...draft, message: written.join("\n\n") }, error);
  for (const line of lines) outbox.forget(line.session);
  const form = placeOf.newProject(draft.channel);
  const here = location.hash;
  const itself = session && placeOf.session(session);
  if (
    here === placeOf.newIn(project) ||
    (itself && (here === itself || here.startsWith(`${itself}/`)))
  )
    location.replace(form);
  else
    toast({
      text: `${name} was not made. ${explain(error)}`,
      link: { label: "Back to the form", href: form },
    });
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
