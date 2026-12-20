// After the app was replaced, the engine of the build before is still running:
// it outlives the app on purpose. It holds the terminals, and ending it ends
// what runs in them, so nobody does that without asking.
//
// The app writes down which build an engine is from when it starts one. Nobody
// else starts an engine for the same data, so what is written down is about the
// one that runs. Without a note, or with another one, the user is asked.

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Outcome, Page, Terminal } from "@goober/protocol";
import { diagnose, system } from "./diagnose.ts";
import { Link } from "./link.ts";
import { lockPath } from "./run-dir.ts";
import type { Started } from "./start.ts";

/** For the old engine to say what is open in it. */
const PATIENCE = 5_000;

/** An engine lets replies, setups and programs end first, within 15 s. */
const TIME_TO_END = 30_000;
const LOOK_AGAIN = 200;

const note = (profile: string): string => join(profile, "engine-build");

/** Remember which build the engine is from that was just started. */
export function noted(
  profile: string,
  build: string | undefined,
  start: () => Promise<Started>,
): () => Promise<Started> {
  return async () => {
    const started = await start();
    if (build !== undefined && started.outcome === "started")
      writeFileSync(note(profile), build, { mode: 0o600 });
    return started;
  };
}

function isNoted(profile: string, build: string): boolean {
  try {
    return readFileSync(note(profile), "utf8") === build;
  } catch {
    return false;
  }
}

export interface UpdateOptions {
  dataDir: string;
  profile: string;
  /** Of the engine in this app. */
  build: string | undefined;
  mayRestart(words: { message: string; detail: string }): Promise<boolean>;
  log: (line: string) => void;
  /** For tests. */
  timeToEnd?: number;
}

/**
 * Before the app connects. Afterwards the engine of this build can start,
 * unless the user wants to keep the one that runs.
 */
export async function settleEngine(options: UpdateOptions): Promise<void> {
  const { dataDir, profile, build, mayRestart, log } = options;
  if (build === undefined || isNoted(profile, build)) return;
  const lock = lockPath(dataDir);
  // There has never been an engine here.
  if (!existsSync(lock)) return;
  // One that the app runs inside of can't be ended from here.
  if ((await diagnose(lock)) !== "closed") return;
  const open = await openTerminals(dataDir);
  if (!(await mayRestart(wordsFor(open)))) {
    log("the engine of another build goes on");
    return;
  }
  const ended = await end(lock, options.timeToEnd ?? TIME_TO_END);
  log(ended ? "the engine of another build has ended" : "it did not end");
}

/** `open` is undefined when the engine could not say, or not in words we know. */
export function wordsFor(open: number | undefined): {
  message: string;
  detail: string;
} {
  const terminals =
    open === undefined
      ? "Terminals can be open in it, and this app can't tell."
      : open === 0
        ? "No terminal is open in it."
        : `${open} ${open === 1 ? "terminal is" : "terminals are"} open in it.`;
  const later =
    open === undefined
      ? "If you choose Not now, it goes on, and this version can only connect to it if both understand each other."
      : "If you choose Not now, it goes on and you can use it. Some things in this version may not work with it.";
  return {
    message: "The engine of another version of Goober is still running.",
    detail: `${terminals} Restarting it ends every program in its terminals, and stops replies and workspace setups that are not finished. Everything that Goober has stored stays.\n\n${later} Goober asks again the next time you open it.`,
  };
}

async function openTerminals(dataDir: string): Promise<number | undefined> {
  const link = new Link({
    dataDir,
    // Only to ask the one that runs. It isn't the app that connects yet.
    startEngine: async () => ({ outcome: "running" }),
    log: () => {},
  });
  const connected = new Promise<void>((resolve) => {
    link.onStatus(({ state }) => state === "connected" && resolve());
  });
  const ask = async (): Promise<number | undefined> => {
    await connected;
    let open = 0;
    let after: number | null = null;
    do {
      const params = after === null ? {} : { after };
      const outcome: Outcome = await link.invoke("terminal.list", params);
      if ("error" in outcome) return undefined;
      const page = outcome.result as Page<Terminal>;
      open += page.items.filter(({ state }) => state === "running").length;
      after = page.next;
    } while (after !== null);
    return open;
  };
  link.open();
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<undefined>((resolve) => {
    timer = setTimeout(() => resolve(undefined), PATIENCE);
  });
  const open = await Promise.race([ask(), late]);
  clearTimeout(timer);
  await link.close();
  return open;
}

/** End whoever holds the lock, as the system would. Never by force. */
async function end(lock: string, time: number): Promise<boolean> {
  let told: number | undefined;
  for (const until = Date.now() + time; Date.now() < until; ) {
    // Undefined when that can't be said right now. Two can have it open for a
    // moment, when one only looks.
    const holders = await system.holders(lock);
    if (holders?.length === 0) return true;
    const [pid] = holders ?? [];
    if (holders?.length === 1 && pid !== undefined && pid !== told) {
      told = pid;
      try {
        process.kill(pid, "SIGTERM");
      } catch {
        // It was gone already.
      }
    }
    await new Promise((resolve) => setTimeout(resolve, LOOK_AGAIN));
  }
  return false;
}
