// Starts the app for a test, in a data directory of its own, and puts an end to
// everything it started.

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { chmod, mkdir, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import type { Method, Outcome } from "@goober/protocol";
import {
  test as base,
  type ElectronApplication,
  _electron as electron,
  expect,
  type Page,
} from "@playwright/test";
import { Connection } from "../src/main/engine/connection.ts";
import { system } from "../src/main/engine/diagnose.ts";
import { decodeJson, encodeJson } from "../src/main/engine/frames.ts";
import { readRunDir } from "../src/main/engine/run-dir.ts";
import { tempDir } from "../src/main/engine/testing/stub-engine.ts";
import type { EngineStatus, GooberApi } from "../src/preload/api.ts";

const APP = join(import.meta.dirname, "..");
export const ENGINE = join(APP, "../target/debug/goober-engine");
/**
 * Its providers are scripted and its API keys are in memory. Every test that
 * opens a screen with keys on it uses this one: docs/PROTOCOL.md.
 */
export const TEST_ENGINE = join(
  APP,
  "../target/test-providers/debug/goober-engine",
);
export const ELECTRON = createRequire(import.meta.url)("electron") as string;

declare global {
  interface Window {
    readonly goober: GooberApi;
    statuses: EngineStatus[];
  }
}

/**
 * What the login shell of a test finds. The Mac's own start-up files come before
 * this and add folders where a coding tool can be, and none that somebody has
 * installed is ever to be found or started by a test.
 */
export const PROGRAMS = `export PATH="$HOME/bin:/usr/bin:/bin"\n`;

/** The app with a page full of terminals in it. See bench/prod/stage.ts. */
export const STAGE = join(APP, "dist/stage/main.cjs");
/** The app with kinds of tabs that it doesn't have yet. */
export const STAND_INS = join(APP, "dist/stand-ins/main.cjs");

export interface Launch {
  /** The app itself if left out. */
  app?: string;
  engine?: string;
  executable?: string;
  env?: Record<string, string>;
  /** For Chromium. */
  switches?: string[];
}

/**
 * CI has a screen with one point to a pixel, and most Macs have two. With
 * GOOBER_E2E_SCALE=1 the tests see here what they see there.
 */
const SCREEN = process.env.GOOBER_E2E_SCALE
  ? [`--force-device-scale-factor=${process.env.GOOBER_E2E_SCALE}`]
  : [];

export class Goober {
  readonly dir: string;
  readonly #apps = new Set<ElectronApplication>();
  app!: ElectronApplication;
  page!: Page;

  constructor(dir: string) {
    this.dir = dir;
  }

  /** Nothing of the environment of whoever runs the tests. */
  env({ engine = ENGINE, env = {} }: Launch = {}): Record<string, string> {
    return {
      HOME: join(this.dir, "home"),
      TMPDIR: process.env.TMPDIR ?? "/tmp",
      PATH: "/usr/bin:/bin",
      GOOBER_DATA_DIR: this.dir,
      GOOBER_ENGINE_BIN: engine,
      GOOBER_WINDOW: "hidden",
      ...env,
    };
  }

  async launch(options: Launch = {}): Promise<Page> {
    this.app = await electron.launch({
      executablePath: options.executable ?? ELECTRON,
      args: [options.app ?? APP, ...SCREEN, ...(options.switches ?? [])],
      env: this.env(options),
      timeout: 60_000,
    });
    this.#apps.add(this.app);
    this.page = await this.app.firstWindow({ timeout: 60_000 });
    await this.page.waitForLoadState();
    await this.page.evaluate(() => {
      window.statuses = [];
      window.goober.onStatus((status) => window.statuses.push(status));
    });
    // An engine that is still starting when a test ends would be missed when
    // the test cleans up.
    await expect
      .poll(() => this.page.evaluate(() => window.statuses.at(-1)?.state))
      .toMatch(/^(connected|reconnecting)$/);
    // The app waits a moment for the place that it opens at, and a test that
    // looks at the page without waiting for something in it would find nothing.
    await this.page.waitForFunction(
      () => document.getElementById("root")?.childElementCount !== 0,
    );
    return this.page;
  }

  /** Start the app as a program that nobody looks into. */
  run(env: Record<string, string>): Promise<{ code: number; stderr: string }> {
    return new Promise((resolve) => {
      execFile(ELECTRON, [APP], { env, timeout: 60_000 }, (err, _, stderr) =>
        resolve({ code: err === null ? 0 : Number(err.code ?? -1), stderr }),
      );
    });
  }

  async connected(): Promise<void> {
    await expect(this.page.locator(".connection")).toHaveText("Connected");
  }

  async close(): Promise<void> {
    this.#apps.delete(this.app);
    await this.app.close();
  }

  /** A program that stands in for the engine. `$ENGINE` is the real one. */
  async program(body: string): Promise<string> {
    const path = join(this.dir, "program");
    await writeFile(path, `#!/bin/sh\nENGINE='${ENGINE}'\n${body}\n`);
    await chmod(path, 0o755);
    return path;
  }

  /** The engine of this data directory, found by the lock that it holds. */
  async enginePid(): Promise<number | undefined> {
    const lock = join(this.dir, "run/lock");
    if (!existsSync(lock)) return undefined;
    const holders = await system.holders(lock);
    // Undefined means that it took too long to find out, and not that there is
    // none. And one that only looks whether it can have the lock holds it for a
    // moment.
    if (holders === undefined || holders.length > 1) return this.enginePid();
    return holders[0];
  }

  /** Stop the engine and wait until it has gone. */
  async stopEngine(signal: NodeJS.Signals = "SIGTERM"): Promise<void> {
    const pid = await this.enginePid();
    if (pid === undefined || pid === process.pid) return;
    process.kill(pid, signal);
    await expect.poll(() => isRunning(pid)).toBe(false);
  }

  /** Call the engine from outside the app, as another client. */
  async call(method: Method, params = {}): Promise<Outcome> {
    const address = await readRunDir(this.dir);
    if (address === undefined) throw new Error("there is no engine");
    const purpose = { channel: "control" } as const;
    const connection = await Connection.open(address, purpose, 60_000);
    return new Promise((resolve, reject) => {
      connection.listen({
        frame: ({ payload }) => {
          resolve(decodeJson(payload) as Outcome);
          connection.destroy();
        },
        closed: () => reject(new Error("the engine hung up")),
      });
      connection.send(encodeJson({ id: 1, method, params }));
    });
  }

  async end(): Promise<void> {
    for (const app of this.#apps) await app.close();
    await this.stopEngine();
    await rm(this.dir, { recursive: true, force: true, maxRetries: 5 });
  }
}

export function isRunning(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

export const test = base.extend<{ goober: Goober }>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright reads the names.
  goober: async ({}, use) => {
    const dir = await tempDir();
    await mkdir(join(dir, "home"));
    await writeFile(join(dir, "home/.zprofile"), PROGRAMS);
    const goober = new Goober(dir);
    await use(goober);
    await goober.end();
  },
});
export { expect };
