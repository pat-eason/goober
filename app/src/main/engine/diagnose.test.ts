import { open, rm } from "node:fs/promises";
import { join } from "node:path";
import { expect, test, vi } from "vitest";
import { diagnose, type Processes, system } from "./diagnose.ts";
import { tempDir } from "./testing/stub-engine.ts";

// Only ends a test that has failed. Nothing here depends on speed.
vi.setConfig({ testTimeout: 60_000, hookTimeout: 60_000 });

const APP = 50;
const processes = (
  holders: number[] | undefined,
  parents: [number, number][] | undefined,
): Processes => ({
  holders: async () => holders,
  parents: async () => parents && new Map(parents),
});
const ask = (...table: Parameters<typeof processes>) =>
  diagnose("lock", APP, processes(...table));

test("an app below the engine is inside a terminal, at any depth", async () => {
  const chain: [number, number][] = [
    [APP, 40],
    [40, 30],
    [30, 20],
    [20, 1],
  ];
  for (const engine of [40, 30, 20])
    expect(await ask([engine], chain)).toBe("inside_terminal");
});

test("an engine that the app started is not above it", async () => {
  const table: [number, number][] = [
    [APP, 1],
    [60, APP],
  ];
  expect(await ask([60], table)).toBe("closed");
});

test("nobody holds the lock, so there is no engine", async () => {
  expect(await ask([], [[APP, 1]])).toBe("no_engine");
});

test("what could not be found out is not claimed", async () => {
  expect(await ask(undefined, [[APP, 1]])).toBe("closed");
  expect(await ask([60], undefined)).toBe("closed");
  // The app holding the lock file itself says nothing about where it runs.
  expect(await ask([APP], [[APP, 1]])).toBe("closed");
  const ring: [number, number][] = [
    [APP, 40],
    [40, APP],
  ];
  expect(await ask([60], ring)).toBe("closed");
});

test("macOS says who has the file open and who started whom", async () => {
  const dir = await tempDir();
  const path = join(dir, "lock");
  const file = await open(path, "a");
  expect(await system.holders(path)).toEqual([process.pid]);
  await file.close();
  expect(await system.holders(path)).toEqual([]);
  expect((await system.parents())?.get(process.pid)).toBe(process.ppid);
  await rm(dir, { recursive: true });
});
