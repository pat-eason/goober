import { chmod, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { engineEnvironment, findEngine, startEngine } from "./start.ts";
import { tempDir } from "./testing/stub-engine.ts";

// Only ends a test that has failed. Nothing here depends on speed.
vi.setConfig({ testTimeout: 60_000, hookTimeout: 60_000 });

let dir: string;
beforeEach(async () => {
  dir = await tempDir();
});
afterEach(() => rm(dir, { recursive: true, force: true }));

async function program(body: string, path = join(dir, "engine")) {
  await writeFile(path, `#!/bin/sh\n${body}\n`);
  await chmod(path, 0o755);
  return path;
}

test("the engine gets a chosen environment and none of the keys", () => {
  const own = {
    HOME: "/home/example",
    SHELL: "/bin/zsh",
    PATH: "/somewhere/else",
    LC_TERMINAL: "x",
    ANTHROPIC_API_KEY: "canary",
    OPENAI_API_KEY: "canary",
    GITHUB_TOKEN: "canary",
    NODE_OPTIONS: "--require=/tmp/x.js",
    DYLD_INSERT_LIBRARIES: "/tmp/x.dylib",
    GOOBER_ENGINE_BIN: "/tmp/x",
    GOOBER_DATA_DIR: "/not/this/one",
  };
  expect(engineEnvironment(own, "/data")).toEqual({
    HOME: "/home/example",
    SHELL: "/bin/zsh",
    PATH: "/usr/bin:/bin:/usr/sbin:/sbin",
    GOOBER_DATA_DIR: "/data",
  });
});

test("a development build starts the engine it is told to, by whole path", async () => {
  const path = await program("exit 0");
  const find = (name?: string) =>
    findEngine({
      packaged: false,
      resources: dir,
      env: { PATH: dir, ...(name && { GOOBER_ENGINE_BIN: name }) },
    });
  expect(find(path)).toBe(path);
  expect(() => find()).toThrow("set GOOBER_ENGINE_BIN");
  expect(() => find("engine")).toThrow("must be absolute");
  expect(() => find(dir)).toThrow("engine_missing");
  await chmod(path, 0o644);
  expect(() => find(path)).toThrow("engine_missing");
});

test("a packaged app starts its own engine, whatever it is told", async () => {
  const other = await program("exit 0");
  const from = {
    packaged: true,
    resources: join(dir, "Resources"),
    env: { GOOBER_ENGINE_BIN: other },
  };
  expect(() => findEngine(from)).toThrow("engine_missing");
  await mkdir(join(dir, "Resources/bin"), { recursive: true });
  const own = await program("", join(dir, "Resources/bin/goober-engine"));
  expect(findEngine(from)).toBe(own);
});

test("starting passes one argument, that environment and nothing else", async () => {
  const path = await program(
    'printf "%s\\n" "$#" "$@" "$KEY" "$GOOBER_DATA_DIR" >"$GOOBER_DATA_DIR/seen"; pwd >>"$GOOBER_DATA_DIR/seen"',
  );
  process.env.KEY = "canary";
  const started = await startEngine(path, engineEnvironment(process.env, dir));
  delete process.env.KEY;
  expect(started).toEqual({ outcome: "started" });
  expect(await readFile(join(dir, "seen"), "utf8")).toBe(
    `1\n--daemonize\n\n${dir}\n/\n`,
  );
});

test("what became of it is in the exit code", async () => {
  expect(await startEngine(await program("exit 75"), {})).toEqual({
    outcome: "running",
  });
  expect(
    await startEngine(await program("echo no disk >&2; exit 1"), {}),
  ).toEqual({ outcome: "failed", complaint: "no disk\n" });
  expect(await startEngine(join(dir, "missing"), {})).toMatchObject({
    outcome: "failed",
  });
});
