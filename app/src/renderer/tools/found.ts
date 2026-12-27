// Which coding tools this Mac has. Finding one starts the login shell and the
// tool itself, so what was found is kept here for every screen, and is looked
// for again only when somebody asks or comes back after a while.

import type { CodingToolChecked } from "@goober/protocol";
import { useEffect } from "react";
import { create } from "zustand";
import { explain, hasCode } from "../nav/data/problems.ts";
import { call, useEngineStatus } from "../shell/engine.ts";
import { RUNNABLE, type Runnable } from "./names.ts";

/**
 * - `ready`: Goober can start it.
 * - `too_old`, `unsupported`: it is there, and an update helps.
 * - `missing`: neither the shell nor the user's path leads to one.
 * - `silent`: it is there, and doesn't say which version it is.
 * - `shell`: the login shell hangs, so nothing could be looked for.
 */
export type Found =
  | ({ is: "ready" | "too_old" | "unsupported" } & Pick<
      CodingToolChecked,
      "version" | "oldest" | "path" | "at_path"
    >)
  | { is: "missing" | "silent" | "shell" }
  | { is: "failed"; problem: string };

export interface Look {
  /** What was found last. Undefined before that, and once the user asks again. */
  readonly found?: Found | undefined;
  /** It takes longer than anybody would expect. */
  readonly slow?: boolean;
}

export type Looks = Readonly<Record<Runnable, Look>>;

/** When a wait needs a word about it. A slow login shell takes one or two. */
const SLOW = 4_000;

/** How long an answer is good for, for somebody who only comes by. */
const KEEPS = {
  ready: 5 * 60_000,
  /** Somebody who has just installed it wants to see it. */
  absent: 5_000,
  /** Looking costs the full patience of the engine each time. */
  stuck: 60_000,
};

export const useLooks = create<Looks>()(() => ({ claude: {}, codex: {} }));

const put = (tool: Runnable, look: Look): void =>
  useLooks.setState({ [tool]: look });

/** The number of the round that counts, and when the last one was over. */
const rounds = { claude: 0, codex: 0 };
const asking = { claude: false, codex: false };
const answered = { claude: 0, codex: 0 };

function sort(checked: CodingToolChecked): Found {
  const { version, oldest, path, at_path, too_old, unsupported } = checked;
  const is = too_old ? "too_old" : unsupported ? "unsupported" : "ready";
  return { is, version, oldest, path, at_path };
}

function failure(error: unknown): Found | undefined {
  if (hasCode(error, "coding_tool_not_found")) return { is: "missing" };
  if (hasCode(error, "coding_tool_silent")) return { is: "silent" };
  if (hasCode(error, "login_shell_silent")) return { is: "shell" };
  // The bar at the bottom says so, and it is asked again with the next one.
  if (hasCode(error, "connection_lost") || hasCode(error, "not_connected"))
    return undefined;
  return { is: "failed", problem: explain(error) };
}

async function ask(tool: Runnable): Promise<Found | undefined> {
  const round = ++rounds[tool];
  asking[tool] = true;
  const isLast = () => round === rounds[tool];
  const wait = setTimeout(() => {
    if (isLast()) put(tool, { ...useLooks.getState()[tool], slow: true });
  }, SLOW);
  const found = await call("coding_tool.check", { tool }).then(sort, failure);
  clearTimeout(wait);
  // Somebody has set another path since, and what counts is what follows that.
  if (!isLast()) return undefined;
  asking[tool] = false;
  answered[tool] = found === undefined ? 0 : Date.now();
  put(tool, { found: found ?? useLooks.getState()[tool].found });
  return found;
}

/** The user wants to know. What was there before is not shown meanwhile. */
export function lookAgain(tool: Runnable): Promise<Found | undefined> {
  put(tool, {});
  return ask(tool);
}

function keeps(found: Found | undefined): number {
  switch (found?.is) {
    case undefined:
      return 0;
    case "ready":
      return KEEPS.ready;
    case "silent":
    case "shell":
    case "failed":
      return KEEPS.stuck;
    default:
      return KEEPS.absent;
  }
}

/**
 * The user wants to know, on a screen that is about something else. The last answer
 * stays there until there is another one.
 */
export const lookNow = (tool: Runnable): void => void ask(tool);

/** Unless that is going on, or was not long ago. It keeps the last answer. */
export function lookIfOld(tool: Runnable): void {
  const { found } = useLooks.getState()[tool];
  if (asking[tool] || Date.now() - answered[tool] < keeps(found)) return;
  void ask(tool);
}

/** Ahead of a list that only opens later. It does nothing the second time. */
export function lookOnce(): void {
  for (const tool of RUNNABLE)
    if (useLooks.getState()[tool].found === undefined) lookIfOld(tool);
}

/**
 * What was found, on a screen that shows it. It also looks when the user comes
 * back to the window: they may have installed one in the meantime.
 */
export function useTools(): Looks {
  const connected = useEngineStatus().state === "connected";
  useEffect(() => {
    if (!connected) return;
    const again = () => {
      for (const tool of RUNNABLE) lookIfOld(tool);
    };
    again();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [connected]);
  return useLooks();
}
