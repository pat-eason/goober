// A program that stands in for a coding tool, for tests of what the app shows of
// a coding run. It is the one of the engine's own tests. No real tool is ever
// started: the path of the shell has this one in it and none that is installed.

import { existsSync } from "node:fs";
import { open, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun } from "@goober/protocol";
import { expect } from "@playwright/test";
import { placeStandIn } from "./made-once.ts";
import type { Workspace } from "./workspace.ts";

/** What the app calls this tool. */
export const TOOL = "Claude Code";

const homeOf = (ws: Workspace) => join(ws.goober.dir, "home");

/** Put it where the shell of the user finds it. */
export async function installTool(ws: Workspace): Promise<void> {
  const home = homeOf(ws);
  await placeStandIn("claude", join(home, "bin/claude"));
  const path = `export PATH="$HOME/bin:/usr/bin:/bin"\n`;
  await writeFile(join(home, ".zprofile"), path);
}

/** One that has started, and takes orders. */
export class Run {
  readonly id: string;
  readonly terminal: string;
  readonly #ws: Workspace;
  readonly #dir: string;

  constructor(ws: Workspace, run: CodingRun) {
    this.#ws = ws;
    this.id = run.id;
    this.terminal = run.terminal_id as string;
    this.#dir = join(homeOf(ws), "tools", this.terminal);
  }

  /** Resolves once it takes orders. */
  async ready(): Promise<this> {
    // While other things are being built that takes a while.
    await expect
      .poll(() => existsSync(join(this.#dir, "call")), { timeout: 40_000 })
      .toBe(true);
    return this;
  }

  async #done(): Promise<number> {
    const path = join(this.#dir, "done");
    const text = await readFile(path, "utf8").catch(() => "");
    return text.split("\n").length - 1;
  }

  /** Resolves once the tool has done it. */
  async #order(order: object): Promise<void> {
    const before = await this.#done();
    const pipe = await open(join(this.#dir, "orders"), "a");
    await pipe.write(`${JSON.stringify(order)}\n`);
    await pipe.close();
    await expect.poll(() => this.#done()).toBeGreaterThan(before);
  }

  /** Report one of the events that the documentation of the tool names. */
  fire(event: string, input: object = {}): Promise<void> {
    return this.#order({ fire: event, input, wait: true });
  }

  works(): Promise<void> {
    return this.fire("UserPromptSubmit", { prompt: "go" });
  }

  /** Ask the user whether a command may run. */
  asks(command = "rm -rf build"): Promise<void> {
    const input = { tool_name: "Bash", tool_input: { command } };
    return this.fire("PermissionRequest", input);
  }

  /** The user has answered in the terminal, and it goes on. */
  answered(): Promise<void> {
    const input = { tool_name: "Bash", tool_input: { command: "ls" } };
    return this.fire("PostToolUse", input);
  }

  print(text: string): Promise<void> {
    return this.#order({ print: text });
  }

  /** As when the user empties the conversation, which begins another one. */
  async goesElsewhere(session: string): Promise<void> {
    await this.#order({ session });
    await this.fire("SessionStart", { source: "clear" });
  }

  /** Stopped as with Control and Z, so it can do nothing at all. */
  stops(): Promise<void> {
    return this.#order({ stop: true });
  }

  async state(): Promise<string> {
    return (await this.#ws.call("coding_run.get", { id: this.id })).state;
  }

  async ends(): Promise<void> {
    await this.#order({ exit: 0 });
    await expect.poll(() => this.state()).toMatch(/^(ended|parked)$/);
  }
}

/** Has no tab until somebody opens one. */
export async function startRun(ws: Workspace, project: string): Promise<Run> {
  const params = { project_id: project, cols: 80, rows: 24 };
  const outcome = await ws.goober.call("coding_run.start", params);
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  const { value } = outcome.result as { value: CodingRun };
  return new Run(ws, value).ready();
}
