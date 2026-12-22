// What Goober says about the coding tools: which of them it found, what to do
// next, and which one builds. Each sentence takes the name of its tool from
// names.ts.

import type { CodingRunLive } from "@goober/protocol";
import type { Found, Look } from "./found.ts";
import {
  isRunnable,
  nameOf,
  PROGRAMS,
  RUNNABLE,
  type Runnable,
} from "./names.ts";

type Looks = Readonly<Record<Runnable, Look>>;

/** In place of a path, for a tool that has none to show. */
export function placeWords(found: Found | undefined): string {
  switch (found?.is) {
    case undefined:
      return "Looking for it";
    case "missing":
      return "Not found on this Mac";
    case "shell":
    case "failed":
      return "Goober couldn't look";
    default:
      return "On this Mac. Goober can't tell where.";
  }
}

/**
 * The one thing to do about a tool that can't build. Nothing for `ready`. They
 * stand below its name, and fit on two lines in the smallest window.
 */
export function nextWords(
  tool: Runnable,
  { found, slow }: Look,
  /** The user has given a path. */
  hasPath: boolean,
): string | undefined {
  switch (found?.is) {
    case undefined:
      return slow
        ? "This takes longer than usual. Goober waits up to 20 seconds for your login shell."
        : undefined;
    case "missing":
      return hasPath
        ? "Install it, or correct the path. Goober looks again when you come back."
        : "Install it, or say where it is if you have it. Goober looks again when you come back.";
    case "too_old":
      return `Goober needs ${found.oldest} or newer. Update it the way you installed it, then check again.`;
    case "unsupported":
      return "This version doesn't take what Goober passes to it. Update it, then check again.";
    case "silent":
      return `It didn't say its version. Type ${PROGRAMS[tool]} --version in a terminal to see why, then check again.`;
    case "shell":
      return "Your login shell didn't finish starting. Open a new terminal to see why, then check again.";
    case "failed":
      return found.problem;
    default:
      return undefined;
  }
}

const isReady = ({ found }: Look): boolean => found?.is === "ready";

/**
 * The answer at the top: whether anything can build, and with what. `chosen` is
 * the setting, which can name one that isn't there.
 */
export function answerWords(looks: Looks, chosen: string | undefined): string {
  const all = RUNNABLE.map((tool) => looks[tool].found?.is);
  if (chosen === undefined || all.includes(undefined))
    return "Looking for your coding tools.";
  const ready = RUNNABLE.filter((tool) => isReady(looks[tool]));
  const [first] = ready;
  if (first === undefined) {
    if (all.every((is) => is === "missing"))
      return "You don't have one yet. You can talk with your agents without one.";
    return all.every((is) => is === "shell" || is === "failed")
      ? "Goober couldn't look for your coding tools."
      : "None of them can build yet. What helps is below.";
  }
  const name = nameOf(chosen);
  if (ready.some((tool) => tool === chosen))
    return ready.length === 1
      ? `${name} is ready, and new builds use it.`
      : `Both are ready. New builds use ${name}, unless a project says otherwise.`;
  const why = !isRunnable(chosen)
    ? "which Goober can't start"
    : looks[chosen].found?.is === "missing"
      ? "which isn't here"
      : "which can't build yet";
  return ready.length === 1
    ? `${nameOf(first)} is ready. New builds are still set to ${name}, ${why}. Choose ${nameOf(first)} to build with it.`
    : `Both are ready. New builds are still set to ${name}, ${why}. Choose one of these two.`;
}

/**
 * Below the choice of a project, about the tool that would build in it.
 * `others`: there is another one to choose.
 */
export function projectWords(
  tool: string,
  look: Look | undefined,
  others: boolean,
): string {
  const name = nameOf(tool);
  const instead = others ? " Choose another one." : "";
  if (look === undefined)
    return `Goober can't start ${name}, so nothing can be built here yet.${instead}`;
  switch (look.found?.is) {
    case undefined:
      return `Looking for ${name}.`;
    case "ready":
      return `${name} ${look.found.version} is ready.`;
    case "missing":
      return `${name} isn't on this Mac, so nothing can be built here yet.${instead}`;
    case "too_old":
    case "unsupported":
      return `${name} ${look.found.version} needs an update before it can build here.`;
    default:
      return `Goober couldn't check ${name}.`;
  }
}

/** After the name of a tool that a project has and that can't build now. */
export function absentWords(look: Look | undefined): string | undefined {
  if (look === undefined) return "can't be started";
  switch (look.found?.is) {
    case "missing":
      return "not found";
    case "too_old":
    case "unsupported":
      return "needs an update";
    case "silent":
    case "shell":
    case "failed":
      return "not checked";
    default:
      return undefined;
  }
}

/**
 * Why Goober can't say more about a run, by the tool of that run. Undefined
 * while there is nothing to explain.
 */
export function runWords(
  tool: string,
  reason: CodingRunLive["reason"],
): string | undefined {
  const name = nameOf(tool);
  switch (reason) {
    case "not_reported":
      return `${name} hasn't started. Check the terminal.`;
    case "untracked":
      return `Goober only knows that ${name} is running. Until your first message that's normal.`;
    case "silent":
      return `${name} has reported nothing for a while. Its terminal shows what it does.`;
    case "stopped":
      return `${name} was paused in its terminal, so nothing goes on.`;
    case "question":
      return `${name} asks you something.`;
    default:
      return undefined;
  }
}

/** Where somebody looks for a way to park a run that has none. */
export const noParkWords = (tool: string): string =>
  `${nameOf(tool)} can't be parked, because it doesn't tell Goober what is still running. Close the terminal, then resume it here.`;
