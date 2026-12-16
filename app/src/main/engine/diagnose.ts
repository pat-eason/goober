// Why the engine hung up without a word.
//
// It does that on purpose to every process that descends from it, so that a
// program in one of its terminals learns nothing. An app that was opened from
// such a terminal therefore has to find out by itself, from outside the
// connection: who runs the engine, and is that one of our ancestors?

import { execFile } from "node:child_process";
import type { Cause } from "../../preload/api.ts";

/** Neither program may hold up a reconnect for long. */
const PATIENCE = 5_000;

/** Chains longer than this are not followed, as in the engine. */
const MAX_DEPTH = 256;

export interface Processes {
  /** Who has this file open. Undefined when that cannot be said. */
  holders(path: string): Promise<number[] | undefined>;
  /** The parent of every process there is, or undefined. */
  parents(): Promise<Map<number, number> | undefined>;
}

/**
 * `lock` is the file that the engine keeps open, and locked, from its first
 * moment to its last. So whoever holds it is the engine, whether or not it is
 * the one this app started. Claims nothing that was not found out.
 */
export async function diagnose(
  lock: string,
  self = process.pid,
  processes: Processes = system,
): Promise<Extract<Cause, "no_engine" | "inside_terminal" | "closed">> {
  const holders = await processes.holders(lock);
  if (holders === undefined) return "closed";
  if (holders.length === 0) return "no_engine";
  const parents = await processes.parents();
  if (parents === undefined) return "closed";
  let at = parents.get(self);
  for (let depth = 0; at !== undefined && depth < MAX_DEPTH; depth++) {
    if (holders.includes(at)) return "inside_terminal";
    at = parents.get(at);
  }
  return "closed";
}

export const system: Processes = {
  async holders(path) {
    // Exits with 1 both when nobody has the file open and when it failed, but
    // only says something when it failed.
    const { code, stdout, stderr } = await run("/usr/sbin/lsof", [
      "-w",
      "-n",
      "-P",
      "-t",
      "--",
      path,
    ]);
    if (code === 0) return numbers(stdout);
    return code === 1 && stdout === "" && stderr === "" ? [] : undefined;
  },
  async parents() {
    const { code, stdout } = await run("/bin/ps", ["-A", "-o", "pid=,ppid="]);
    if (code !== 0) return undefined;
    const parents = new Map<number, number>();
    for (const line of stdout.split("\n")) {
      const [pid, parent] = numbers(line);
      if (pid !== undefined && parent !== undefined) parents.set(pid, parent);
    }
    return parents;
  },
};

const numbers = (text: string): number[] =>
  text.split(/\s+/).filter(Boolean).map(Number).filter(Number.isSafeInteger);

function run(
  program: string,
  args: string[],
): Promise<{ code: number | undefined; stdout: string; stderr: string }> {
  return new Promise((resolve) => {
    const options = { env: {}, timeout: PATIENCE, maxBuffer: 4 * 1024 * 1024 };
    execFile(program, args, options, (err, stdout, stderr) => {
      const code = err === null ? 0 : err.code;
      resolve({
        code: typeof code === "number" ? code : undefined,
        stdout,
        stderr,
      });
    });
  });
}
