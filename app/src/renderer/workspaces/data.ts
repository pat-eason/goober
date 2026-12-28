// The repositories that the engine has, kept as everything else of the engine is
// (see nav/data/mirror.ts), and everything that can be done with them and with
// the folders that are made from them. The state of a project's folder is part
// of the project: see nav/data/workspace.ts.

import type {
  Project,
  RemoteFetched,
  Repository,
  RepositoryDetails,
  RepositoryRefs,
  Setup,
  SetupLog,
  SetupSaved,
  TextPurge,
  WorkspaceRecovery,
  WorkspaceRemoval,
  WorkspaceReport,
  WorkspacesRoot,
} from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { create } from "zustand";
import { type Kind, Mirror } from "../nav/data/mirror.ts";
import { hasCode, Refusal } from "../nav/data/problems.ts";
import { call, follow } from "../shell/engine.ts";
import { FOLDER } from "./words.ts";

/** A list leaves the setup out, so it is undefined until it was asked for. */
export type RepositoryEntry = Repository & {
  setup?: {
    /** Names the command. Another one has another id, also with the same words. */
    id: string | null;
    command: string;
    files: readonly string[];
  };
};

const entryOf = ({
  repository,
  setup_command,
  setup_command_id,
  copy_files,
}: RepositoryDetails): RepositoryEntry => ({
  ...repository,
  setup: {
    id: setup_command_id,
    command: setup_command ?? "",
    files: copy_files,
  },
});

/** Nothing newer will be said about it. */
const GONE = { seq: Number.MAX_SAFE_INTEGER, value: undefined };

const repositories: Kind<RepositoryEntry> = {
  async all() {
    const first = await call("repository.list", {});
    const items = [...first.items];
    for (let { next } = first; next !== null; ) {
      const page = await call("repository.list", { after: next });
      items.push(...page.items);
      next = page.next;
    }
    return { seq: first.seq, items: items.map((each) => [each.id, each]) };
  },
  async one(id) {
    try {
      const { seq, value } = await call("repository.get", { id });
      return { seq, value: entryOf(value) };
    } catch (error) {
      if (!hasCode(error, "repository_not_found")) throw error;
      return GONE;
    }
  },
  about: (event) =>
    event.entity_type === "repository" ? event.entity_id : undefined,
};

const mirror = new Mirror({ repositories }, follow);
let started = false;

/** Nothing is asked for before somebody wants to know, and from then on. */
function watch(changed: () => void): () => void {
  if (!started) {
    started = true;
    window.goober.onStatus(({ state }) => {
      if (state === "connected") mirror.connected();
    });
  }
  return mirror.watch(changed);
}

const all = () => mirror.state().things.repositories;

/** Also those that were removed, because projects still name them. */
export const useRepositories = (): ReadonlyMap<string, RepositoryEntry> =>
  useSyncExternalStore(watch, all, all);

/** The same for once, for somebody who has them on the screen already. */
export const readRepositories = all;

export function useRepository(
  id: string | null | undefined,
): RepositoryEntry | undefined {
  const read = () => all().get(id ?? "");
  return useSyncExternalStore(watch, read, read);
}

/** Whether the app knows yet which repositories there are. */
export function useRepositoriesKnown(): boolean {
  const read = () => mirror.state().phase === "ready";
  return useSyncExternalStore(watch, read, read);
}

/** The setup too, which the list does not have. */
export const loadRepository = (id: string): void =>
  mirror.refresh("repositories", id);

// Repositories ------------------------------------------------------------------

/** `path` is the top folder of a checkout, as the user chose it. */
export async function addRepository(path: string): Promise<string> {
  const { seq, value } = await call("repository.add", { main_path: path });
  const { id } = value.repository;
  mirror.put("repositories", id, { seq, value: entryOf(value) });
  return id;
}

export async function updateRepository(change: {
  id: string;
  name?: string;
  /** Empty for the branch that is checked out when a project starts. */
  default_base_ref?: string;
}): Promise<void> {
  const { seq, value } = await call("repository.update", change);
  mirror.put("repositories", change.id, { seq, value: entryOf(value) });
}

/**
 * Store what the user typed, and nothing else: it is the one text that Goober
 * runs in a shell. Says whether the text from before is deleted.
 */
export async function saveSetup(
  id: string,
  { command, files }: { command: string; files: readonly string[] },
): Promise<SetupSaved["old_text"]> {
  const { seq, value } = await call("repository.set_setup", {
    id,
    setup_command: command,
    copy_files: [...files],
  });
  mirror.put("repositories", id, { seq, value: entryOf(value.details) });
  return value.old_text;
}

/**
 * Refuse to go on when the setup that the user has in front of them is not the
 * one that would run. Another window can have changed it a moment ago. They see
 * the new one after this.
 */
export async function checkSetup(
  id: string,
  { command, files }: { command: string; files: readonly string[] },
): Promise<void> {
  const { seq, value } = await call("repository.get", { id });
  mirror.put("repositories", id, { seq, value: entryOf(value) });
  const same =
    (value.setup_command ?? "") === command &&
    value.copy_files.length === files.length &&
    value.copy_files.every((file, at) => file === files[at]);
  if (!same)
    throw new Refusal(
      "The setup of this repository was changed a moment ago. Look at it again.",
      "setup_command",
    );
}

export async function removeRepository(id: string): Promise<TextPurge> {
  const { value } = await call("repository.remove", { id });
  loadRepository(id);
  return value;
}

export const readRefs = (id: string): Promise<RepositoryRefs> =>
  call("repository.refs", { id });

/**
 * Get what is new from its remotes. It uses the network, so only after a click that
 * says so. `hosts` is where it goes, as it was on the screen: an agent can have
 * changed that since. Those that nothing came from are in the answer.
 */
export const fetchFrom = async (
  id: string,
  hosts: readonly string[],
): Promise<RemoteFetched[]> =>
  (await call("repository.fetch", { id, hosts: [...hosts] })).remotes.filter(
    ({ code }) => code !== null,
  );

/** The repository that a pull request is of, and the host that has it. */
export async function findPullRequest(
  link: string,
): Promise<{ repository: string; host: string | undefined } | undefined> {
  const asked = { link };
  const found = await call("repository.find_pull_request", asked);
  const { repository_id: repository, host } = found;
  return repository === null
    ? undefined
    : { repository, host: host ?? undefined };
}

/**
 * Get the branch of a pull request from its remote, and say what it is called in
 * full. It uses the network, so only after a click that says so.
 */
export async function fetchPullRequest(
  id: string,
  link: string,
  /** The host that the user has seen for it. */
  host: string | undefined,
): Promise<string> {
  const hosts = host === undefined ? [] : [host];
  const asked = { id, hosts, pull_request: link };
  const { branch } = await call("repository.fetch", asked);
  if (branch === null) throw new Refusal("The branch didn't come.");
  return branch;
}

/** Why each file cannot be copied, or null. */
export const checkFiles = async (
  id: string,
  files: readonly string[],
): Promise<(string | null)[]> =>
  (await call("repository.check_copy_files", { id, copy_files: [...files] }))
    .codes;

// Where they are made --------------------------------------------------------------

export const readRoot = (): Promise<WorkspacesRoot> =>
  call("workspace.root", {});

/** Without a path, the usual place again. */
export const setRoot = (path?: string): Promise<WorkspacesRoot> =>
  call("workspace.set_root", path === undefined ? {} : { path });

// The setup ------------------------------------------------------------------------

/**
 * What the last attempt in a project was asked to do, as far as this window
 * began it. The engine only says how it goes on.
 */
export const useAttempts = create<
  Readonly<Record<string, Attempt | undefined>>
>()(() => ({}));

/** Unknown when somebody else began it, and this window only sees it run. */
type Attempt = Setup | "unknown";

/** Nothing when it is over, and the user has seen how it ended. */
export const noteAttempt = (
  project: string,
  setup: Attempt | undefined,
): void => useAttempts.setState({ [project]: setup });

export const readSetupLog = (id: string, from: number): Promise<SetupLog> =>
  call("workspace.setup_log", { id, from });

export const cancelSetup = (id: string): Promise<unknown> =>
  call("workspace.setup_cancel", { id });

/**
 * With `skip` the command is left out, and the files are copied. `shown` is the
 * id of the command that the user has in front of them: that one runs or none.
 */
export async function retrySetup(
  { id, workspace }: Project,
  setup: Setup,
  shown: string | null = null,
): Promise<void> {
  const before = useAttempts.getState()[id];
  noteAttempt(id, setup);
  try {
    await call("workspace.setup_retry", {
      id: workspace.id,
      setup,
      setup_command_id: shown,
    });
  } catch (error) {
    noteAttempt(id, before);
    throw error;
  }
}

// Going and coming back --------------------------------------------------------------

export const readReport = (id: string): Promise<WorkspaceReport> =>
  call("workspace.report", { id });

/** `seen` is that of the report that the user has in front of them. */
export const removeWorkspace = (
  id: string,
  seen: string,
): Promise<WorkspaceRemoval> => call("workspace.remove", { id, seen });

/**
 * The engine has one code for a place that is taken, and where a project is made
 * that is about its name. Here it is about what lies where the folder was.
 */
async function intoPlace<T>(asked: Promise<T>, words: string): Promise<T> {
  try {
    return await asked;
  } catch (error) {
    throw hasCode(error, "path_exists") ? new Refusal(words) : error;
  }
}

const NEW_FOLDER: readonly WorkspaceRecovery["outcome"][] = [
  "recreated",
  "made",
];

/**
 * `setup` is for a new folder, if it comes to that. `branch` is another name for
 * the branch of one that git could never make.
 */
export async function recoverWorkspace(
  { id, workspace }: Project,
  setup: Setup,
  branch?: string,
): Promise<WorkspaceRecovery> {
  noteAttempt(id, setup);
  let how: WorkspaceRecovery | undefined;
  try {
    how = await intoPlace(
      call("workspace.recover", {
        id: workspace.id,
        setup,
        ...(branch === undefined ? {} : { branch }),
      }),
      "Something else is where the folder belongs. Move that away, and try again.",
    );
    return how;
  } finally {
    // A folder that was there is not set up again.
    if (how === undefined || !NEW_FOLDER.includes(how.outcome))
      noteAttempt(id, undefined);
  }
}

export const restoreFromTrash = (id: string): Promise<WorkspaceRecovery> =>
  intoPlace(
    call("workspace.restore_from_trash", { id }),
    `There is something where the folder was. If you have put the folder back yourself, choose ${FOLDER.rebuild}, and Goober takes it as it is. If not, move that away first.`,
  );

export const forgetWorkspace = async (id: string): Promise<string | null> =>
  (await call("workspace.forget", { id })).rescued;
