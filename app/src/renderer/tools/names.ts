// What the coding tools are called, and what differs between them. A sentence
// takes the name from here, by the tool that a run or a setting has, and never
// has one of its own in it: names.test.ts finds one that somebody wrote out.

import type { CodingTool } from "@goober/protocol";

/** What each program calls itself. */
export const TOOL_NAMES: Readonly<Record<CodingTool, string>> = {
  claude: "Claude Code",
  codex: "Codex",
  opencode: "opencode",
  pi: "pi",
};

/**
 * Those that Goober can start, in the order that they are shown in. The engine
 * stores the other two as well, for later.
 */
export const RUNNABLE = ["claude", "codex"] as const;
export type Runnable = (typeof RUNNABLE)[number];

export const isRunnable = (tool: string): tool is Runnable =>
  (RUNNABLE as readonly string[]).includes(tool);

/** What to type in a terminal. */
export const PROGRAMS: Readonly<Record<Runnable, string>> = {
  claude: "claude",
  codex: "codex",
};

/** Where its makers say how to install it. */
export const MAKERS: Readonly<Record<Runnable, string>> = {
  claude: "https://code.claude.com/docs",
  codex: "https://github.com/openai/codex",
};

/**
 * What the makers of a tool call the plan that can pay for it. The plan is no
 * tool, and it has to be told from one: "Your Claude plan" is what somebody
 * pays for, and the tool is a program on their Mac.
 */
export const PLAN_NAMES = {
  claude_plan: "Claude",
  chatgpt: "ChatGPT",
} as const;

/** The tool whose own sign-in says whether there is a plan. */
export const PLAN_TOOLS = {
  claude_plan: "claude",
  chatgpt: "codex",
} as const satisfies Record<keyof typeof PLAN_NAMES, Runnable>;

/**
 * The tool's own sign-in. It is all that Goober ever types for it, and nothing
 * that anybody wrote is part of it. Without more it signs in with the plan.
 */
export const SIGN_IN: readonly string[] = [PROGRAMS.claude, "auth", "login"];

/**
 * Set in somebody's shell, it gives the tool another folder for what it keeps. A
 * sign-in in a terminal is there then, and the engine doesn't look there.
 */
export const OTHER_FOLDER = "CLAUDE_CONFIG_DIR";

/** The one that reports only once the user has allowed it in the tool itself. */
export const ASKS_FOR_TRUST: Runnable = "codex";

/** Those that don't say what goes on after a turn, so nobody can park them. */
const NEVER_PARKED: ReadonlySet<string> = new Set(["codex"]);
export const canPark = (tool: string): boolean => !NEVER_PARKED.has(tool);

/**
 * The name for a sentence. A run has its tool as text, and an engine that is
 * newer than this window can have one that is not in the table.
 */
export const nameOf = (tool: string): string =>
  Object.hasOwn(TOOL_NAMES, tool) ? TOOL_NAMES[tool as CodingTool] : tool;

/** The engine names no tool. What it says about one begins with this. */
const SOMEBODY = "A coding agent ";

/** The same with the name of the tool, if it is about one. */
export const withName = (words: string, tool: string | null): string =>
  tool !== null && words.startsWith(SOMEBODY)
    ? `${nameOf(tool)} ${words.slice(SOMEBODY.length)}`
    : words;
