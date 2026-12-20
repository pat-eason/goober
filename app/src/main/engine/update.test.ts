import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { system } from "./diagnose.ts";
import { tempDir } from "./testing/stub-engine.ts";
import { noted, settleEngine, wordsFor } from "./update.ts";

// Only ends a test that has failed. Nothing here depends on speed.
vi.setConfig({ testTimeout: 60_000, hookTimeout: 60_000 });

// What a whole app does with a real engine is in scripts/test-package.ts.

let dir: string;
let lock: string;
beforeEach(async () => {
  dir = await tempDir();
  lock = join(dir, "run/lock");
});
afterEach(() => rm(dir, { recursive: true, force: true }));

const note = () => readFile(join(dir, "engine-build"), "utf8");

/** Whoever holds the lock is an engine. This one can't be talked to. */
async function engine(answerToEnd: "ends" | "stays") {
  await mkdir(join(dir, "run"), { mode: 0o700, recursive: true });
  await writeFile(lock, "");
  const trap = answerToEnd === "stays" ? "trap '' TERM;" : "";
  // The shell holds it itself, so there is one process and no more.
  const line = `${trap} exec 9<"$1"; echo up; while :; do read -t 1 x <&0; done`;
  const it = spawn("/bin/bash", ["-c", line, "engine", lock]);
  await once(it.stdout, "data");
  return it;
}

async function settle(answer: boolean, build: string | undefined = "new") {
  const asked: string[] = [];
  await settleEngine({
    dataDir: dir,
    profile: dir,
    build,
    async mayRestart({ message, detail }) {
      asked.push(`${message} ${detail}`);
      return answer;
    },
    log: () => {},
    timeToEnd: 1_500,
  });
  return asked;
}

test("only an engine that was started here is noted", async () => {
  const start = (outcome: "started" | "running", build?: string) =>
    noted(dir, build, async () => ({ outcome }))();
  await start("started");
  await start("running", "a");
  await expect(note()).rejects.toThrow("ENOENT");
  expect(await start("started", "a")).toEqual({ outcome: "started" });
  expect(await note()).toBe("a");
  await start("running", "b");
  expect(await note()).toBe("a");
});

test("nobody is asked without an engine of another build", async () => {
  // The first start of all.
  expect(await settle(true)).toEqual([]);
  // It has ended.
  await mkdir(join(dir, "run"), { mode: 0o700 });
  await writeFile(lock, "");
  expect(await settle(true)).toEqual([]);
  // It is from this build, or the app isn't packaged.
  const it = await engine("ends");
  await writeFile(join(dir, "engine-build"), "new");
  expect(await settle(true)).toEqual([]);
  expect(await settle(true, undefined)).toEqual([]);
  expect(it.exitCode).toBeNull();
  it.kill("SIGKILL");
});

test("it goes on unless the user says otherwise", async () => {
  const it = await engine("ends");
  // Nothing is noted, so nobody knows where it comes from.
  const asked = await settle(false);
  expect(asked).toHaveLength(1);
  expect(asked[0]).toContain("this app can't tell");
  expect(it.signalCode).toBeNull();
  const ended = once(it, "exit");
  expect(await settle(true)).toHaveLength(1);
  expect(await ended).toEqual([null, "SIGTERM"]);
  expect(await system.holders(lock)).toEqual([]);
});

test("one that doesn't end is not forced to", async () => {
  const it = await engine("stays");
  expect(await settle(true)).toHaveLength(1);
  expect(it.exitCode).toBeNull();
  expect(it.signalCode).toBeNull();
  it.kill("SIGKILL");
});

test("the question says what is lost", () => {
  const { detail } = wordsFor(2);
  expect(detail).toContain("2 terminals are open in it.");
  expect(detail).toContain("ends every program in its terminals");
  expect(detail).toContain("Everything that Goober has stored stays.");
  expect(wordsFor(1).detail).toContain("1 terminal is open");
  expect(wordsFor(0).detail).toContain("No terminal is open");
});
