// Starting an engine that outlives the app.

import { spawn } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";
import { isAbsolute, join } from "node:path";

/** Names the engine to start, in development only. */
export const ENV_ENGINE = "GOOBER_ENGINE_BIN";

/** `EX_TEMPFAIL`: another engine has this data directory. */
const ALREADY_RUNNING = 75;

/** How much of what a failed engine said is kept. */
const MAX_COMPLAINT = 4_096;

/**
 * What the engine gets of the app's environment, beside its data directory.
 *
 * The app may have been started from a shell that exports API keys, and the
 * engine passes nothing on that it does not have. Programs in terminals still
 * see what the user's own login shell sets, because they are started through
 * it. Add a name here only if its value can never be a secret.
 */
const PASSED_ON = [
  "HOME",
  "USER",
  "LOGNAME",
  "SHELL",
  "TMPDIR",
  "LANG",
  "LC_ALL",
  "LC_CTYPE",
  "TZ",
  "__CF_USER_TEXT_ENCODING",
  // Where launchd put the user's ssh agent. A path to a socket, not a key.
  "SSH_AUTH_SOCK",
  "GOOBER_LOG",
];

/** What launchd gives an app that is opened from the Finder. */
const SYSTEM_PATH = "/usr/bin:/bin:/usr/sbin:/sbin";

export function engineEnvironment(
  own: NodeJS.ProcessEnv,
  dataDir: string,
): Record<string, string> {
  const env: Record<string, string> = {
    PATH: SYSTEM_PATH,
    GOOBER_DATA_DIR: dataDir,
  };
  for (const name of PASSED_ON) {
    const value = own[name];
    if (value !== undefined) env[name] = value;
  }
  return env;
}

/**
 * The engine that this app may start. A packaged app has one, inside itself. A
 * development build has to be told, by absolute path. Neither searches `PATH`,
 * where anybody could have put a program of that name.
 */
export function findEngine(from: {
  packaged: boolean;
  resources: string;
  env: NodeJS.ProcessEnv;
}): string {
  const named = from.env[ENV_ENGINE];
  const path = from.packaged
    ? join(from.resources, "bin", "goober-engine")
    : named;
  if (!path) throw new Error(`set ${ENV_ENGINE} to the engine to use`);
  if (!isAbsolute(path)) throw new Error(`${ENV_ENGINE} must be absolute`);
  if (!isProgram(path))
    throw new Error(
      `engine_missing: there is no engine that can be started at ${path}`,
    );
  return path;
}

function isProgram(path: string): boolean {
  try {
    accessSync(path, constants.X_OK);
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/**
 * - `started`: it is up and can be connected to.
 * - `running`: another engine was there first.
 * - `failed`: it gave up. `complaint` is what it said.
 */
export type Started =
  { outcome: "started" | "running" } | { outcome: "failed"; complaint: string };

/** Resolves once the engine is ready, or is not going to be. */
export function startEngine(
  program: string,
  env: Record<string, string>,
): Promise<Started> {
  return new Promise((resolve) => {
    // This one starts the real engine, waits for it and exits. The real one
    // leaves this session and belongs to launchd, so quitting the app or
    // closing the terminal it was started from does not end it.
    const starter = spawn(program, ["--daemonize"], {
      cwd: "/",
      env,
      shell: false,
      stdio: ["ignore", "ignore", "pipe"],
    });
    let complaint = "";
    starter.stderr.setEncoding("utf8").on("data", (text: string) => {
      complaint = (complaint + text).slice(0, MAX_COMPLAINT);
    });
    starter.once("error", (err) =>
      resolve({ outcome: "failed", complaint: err.message }),
    );
    starter.once("exit", (code) => {
      if (code === 0) resolve({ outcome: "started" });
      else if (code === ALREADY_RUNNING) resolve({ outcome: "running" });
      // What it wrote last may still be on its way.
      else starter.once("close", () => failed());
    });
    const failed = () => resolve({ outcome: "failed", complaint });
  });
}
