// The repositories that the engine has, kept as everything else of the engine is
// (see nav/data/mirror.ts), and everything that can be done with them and with
// the folders that are made from them. The state of a project's folder is part
// of the project: see nav/data/workspace.ts.

import type {
  Project,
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
import { hasCode } from "../nav/data/problems.ts";
import { call, follow } from "../shell/engine.ts";

/** A list leaves the setup out, so it is undefined until it was asked for. */
export type RepositoryEntry = Repository & {
  setup?: { command: string; files: readonly string[] };
};

const entryOf = ({
  repository,
  setup_command,
  copy_files,
}: RepositoryDetails): RepositoryEntry => ({
  ...repository,
  setup: { command: setup_command ?? "", files: copy_files },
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

export async function removeRepository(id: string): Promise<TextPurge> {
  const { value } = await call("repository.remove", { id });
  loadRepository(id);
  return value;
}

export const readRefs = (id: string): Promise<RepositoryRefs> =>
  call("repository.refs", { id });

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
 * What the last attempt in a workspace was asked to do, as far as this window
 * began it. The engine only says how it ends.
 */
export const useAttempts = create<Readonly<Record<string, Setup>>>()(
  () => ({}),
);

export const noteAttempt = (workspace: string, setup: Setup): void =>
  useAttempts.setState({ [workspace]: setup });

export const readSetupLog = (id: string, from: number): Promise<SetupLog> =>
  call("workspace.setup_log", { id, from });

export const cancelSetup = (id: string): Promise<unknown> =>
  call("workspace.setup_cancel", { id });

/** With `skip` the command is left out, and the files are copied. */
export async function retrySetup(id: string, setup: Setup): Promise<void> {
  noteAttempt(id, setup);
  await call("workspace.setup_retry", { id, setup });
}

// Going and coming back --------------------------------------------------------------

/**
 * Ask the engine to look for a folder. What is new comes as an event and changes
 * the project, so there is nothing to wait for.
 */
export const lookForFolder = (id: string): Promise<unknown> =>
  call("workspace.check", { id });

export const readReport = (id: string): Promise<WorkspaceReport> =>
  call("workspace.report", { id });

/** `seen` is that of the report that the user has in front of them. */
export const removeWorkspace = (
  id: string,
  seen: string,
): Promise<WorkspaceRemoval> => call("workspace.remove", { id, seen });

/** Without `setup` nothing is copied and nothing runs in a new folder. */
export async function recoverWorkspace(
  id: string,
  setup?: Setup,
): Promise<WorkspaceRecovery> {
  if (setup !== undefined) noteAttempt(id, setup);
  return call("workspace.recover", {
    id,
    ...(setup === undefined ? {} : { setup }),
  });
}

export const restoreFromTrash = (id: string): Promise<WorkspaceRecovery> =>
  call("workspace.restore_from_trash", { id });

export const forgetWorkspace = async (id: string): Promise<string | null> =>
  (await call("workspace.forget", { id })).rescued;

/** Whether a project has a folder that Goober made. */
export const isWorktree = ({ workspace }: Project): boolean =>
  workspace.kind === "worktree";
