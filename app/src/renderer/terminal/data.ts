// The terminals that the engine has, kept as everything else of the engine is:
// see nav/data/mirror.ts. What is on their screens is not here.

import type { Terminal } from "@goober/protocol";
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
};

const mirror = new Mirror({ terminals }, follow);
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

export type Terminals = ReadonlyMap<string, Terminal>;

const all = (): Terminals => mirror.state().things.terminals;

export const useTerminals = (): Terminals =>
  useSyncExternalStore(watch, all, all);

export const useTerminal = (id: string): Terminal | undefined => {
  const read = () => all().get(id);
  return useSyncExternalStore(watch, read, read);
};

/** Whether the app knows yet which terminals there are. */
export function useTerminalsKnown(): boolean {
  const read = () => mirror.state().phase === "ready";
  return useSyncExternalStore(watch, read, read);
}

/** Ask for one again. Not everything about a terminal makes an event. */
export const refreshTerminal = (id: string): void =>
  mirror.refresh("terminals", id);

/** Start the user's shell, in the folder of a project or the home folder. */
export async function openShell(project?: string): Promise<string> {
  const answer = await call("terminal.spawn", {
    ...usualSize,
    ...(project === undefined ? {} : { project_id: project }),
  });
  mirror.put("terminals", answer.value.id, answer);
  return answer.value.id;
}

/** End what runs in it, if anything does, and forget its screen. */
export async function closeTerminal(id: string): Promise<void> {
  try {
    await call("terminal.close", { id });
  } catch (error) {
    // Somebody was faster, or it was lost with its engine.
    if (!hasCode(error, "terminal_not_found")) throw error;
  }
  if (all().get(id)?.state === "lost") mirror.put("terminals", id, GONE);
  else refreshTerminal(id);
}

/** The program has ended, and some of its output has not been taken yet. */
export async function isFinishing(id: string): Promise<boolean> {
  const { value } = await call("terminal.get", { id });
  return value.state === "running" && value.screen?.finishing === true;
}
