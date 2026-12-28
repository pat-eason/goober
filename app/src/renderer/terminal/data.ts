// The terminals that the engine has, kept as everything else of the engine is:
// see nav/data/mirror.ts. What is on their screens is not here.

import type {
  CloseTerminal,
  Terminal,
  TerminalActivity,
  TerminalTitled,
} from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { type Kind, Mirror } from "../nav/data/mirror.ts";
import { hasCode } from "../nav/data/problems.ts";
import { call, follow } from "../shell/engine.ts";
import { usualSize } from "./emulator/view.ts";

/** Nothing newer will be said about it. */
const GONE = { seq: Number.MAX_SAFE_INTEGER, value: undefined };

const STARTING_MS = 100;

/**
 * The log says that a terminal has started before its program has, and there is
 * nothing to look at until then. No event says when that is.
 */
function awaitScreen({ id, state, screen }: Terminal): void {
  if (state === "running" && screen === null)
    setTimeout(() => refreshTerminal(id), STARTING_MS);
}

const terminals: Kind<Terminal> = {
  async all() {
    const first = await call("terminal.list", {});
    const items = [...first.items];
    for (let { next } = first; next !== null; ) {
      const page = await call("terminal.list", { after: next });
      items.push(...page.items);
      next = page.next;
    }
    items.forEach(awaitScreen);
    return { seq: first.seq, items: items.map((each) => [each.id, each]) };
  },
  async one(id) {
    try {
      const answer = await call("terminal.get", { id });
      awaitScreen(answer.value);
      return answer;
    } catch (error) {
      if (!hasCode(error, "terminal_not_found")) throw error;
      return GONE;
    }
  },
  about: (event) =>
    event.entity_type === "terminal" ? event.entity_id : undefined,
  // It has another title.
  told: ({ kind, payload }) =>
    kind === "terminal.titled" ? (payload as TerminalTitled).id : undefined,
};

const mirror = new Mirror({ terminals }, follow);
let started = false;

/** Nothing is asked for before somebody wants to know, and from then on. */
export function watch(changed: () => void): () => void {
  if (!started) {
    started = true;
    window.goober.onStatus(({ state }) => {
      if (state === "connected") mirror.connected();
    });
  }
  return mirror.watch(changed);
}

export type Terminals = ReadonlyMap<string, Terminal>;

export const all = (): Terminals => mirror.state().things.terminals;

export const useTerminals = (): Terminals =>
  useSyncExternalStore(watch, all, all);

/** Whether the app knows yet which terminals there are. */
export const areKnown = (): boolean => mirror.state().phase === "ready";

export const useTerminal = (id: string): Terminal | undefined => {
  const read = () => all().get(id);
  return useSyncExternalStore(watch, read, read);
};

/** Ask for one again. Not everything about a terminal makes an event. */
export const refreshTerminal = (id: string): void =>
  mirror.refresh("terminals", id);

/**
 * Start the user's shell, in the folder of a project or the home folder, or in
 * `cwd`. `size` is what it will have room for, as far as anybody knows. It is
 * called what `inPlaceOf` was, if that has ended.
 */
export async function openShell({
  project,
  cwd,
  size = usualSize,
  inPlaceOf,
}: {
  project?: string | undefined;
  cwd?: string | undefined;
  size?: { cols: number; rows: number } | undefined;
  inPlaceOf?: string | undefined;
}): Promise<string> {
  const answer = await call("terminal.spawn", {
    ...size,
    ...(project === undefined ? {} : { project_id: project }),
    ...(cwd === undefined ? {} : { cwd }),
    ...(inPlaceOf === undefined ? {} : { in_place_of: inPlaceOf }),
  });
  mirror.put("terminals", answer.value.id, answer);
  return answer.value.id;
}

/**
 * Run a program of the user's in the home folder, instead of their shell. `argv`
 * is a constant of the app, and never anything that somebody wrote.
 */
export async function runInTerminal(argv: readonly string[]): Promise<string> {
  const answer = await call("terminal.spawn", {
    ...usualSize,
    argv: [...argv],
  });
  mirror.put("terminals", answer.value.id, answer);
  return answer.value.id;
}

/** An empty name takes it away. Only what the user typed may come here. */
export function renameTerminal(id: string, typed: string): Promise<void> {
  const name = typed.trim();
  return mirror.change(
    "terminals",
    id,
    (now) => ({ ...now, name: name === "" ? null : { text: name } }),
    () => call("terminal.rename", { id, name }),
  );
}

/**
 * End what runs in it, if anything does, and forget its screen. Only for one
 * that has ended, or after the user has said so.
 */
export async function closeTerminal(id: string): Promise<void> {
  await close({ id });
}

/**
 * The same, but only if nothing is lost by it. Otherwise it goes on, and this
 * says why. The engine decides, right before the end, so nothing can begin in
 * between.
 */
export async function closeIfIdle(
  id: string,
): Promise<"busy" | "unknown" | undefined> {
  const refused = await close({ id, only_if_idle: true });
  if (refused === null) return undefined;
  return refused === "busy" ? "busy" : "unknown";
}

async function close(params: CloseTerminal): Promise<TerminalActivity | null> {
  let refused: TerminalActivity | null = null;
  try {
    ({ refused } = await call("terminal.close", params));
  } catch (error) {
    // Somebody was faster, or it was lost with its engine.
    if (!hasCode(error, "terminal_not_found")) throw error;
  }
  if (refused === null) refreshTerminal(params.id);
  return refused;
}

/** The program has ended, and some of its output has not been taken yet. */
export async function isFinishing(id: string): Promise<boolean> {
  const { value } = await call("terminal.get", { id });
  return value.state === "running" && value.screen?.finishing === true;
}
