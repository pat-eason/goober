import { chmod, mkdir, rm, writeFile } from "node:fs/promises";
import { userInfo } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { tempDir } from "../engine/testing/stub-engine.ts";

const asked: object[] = [];
let answer = 0;
vi.mock("electron", () => ({
  app: { focus() {} },
  dialog: {
    async showMessageBox(question: object) {
      asked.push(question);
      return { response: answer };
    },
  },
}));
vi.stubGlobal("GOOBER_ENGINE_BUILD", "this-build");
const { variant: release } = await import("./release.ts");
const { variant: forTests } = await import("./test.ts");
const { variant: development } = await import("./development.ts");

let dir: string;
beforeEach(async () => {
  dir = await tempDir();
  vi.stubEnv("HOME", "/somewhere/else");
  vi.stubEnv("GOOBER_DATA_DIR", join(dir, "data"));
  vi.stubEnv("GOOBER_ENGINE_BIN", "/usr/bin/true");
  vi.stubEnv("GOOBER_WINDOW", "hidden");
  Object.assign(process, { resourcesPath: dir });
});
afterEach(async () => {
  vi.unstubAllEnvs();
  await rm(dir, { recursive: true, force: true });
});

/** Says which home it was told, and where the data is. */
async function engineInside(): Promise<string> {
  await mkdir(join(dir, "bin"));
  const path = join(dir, "bin/goober-engine");
  await writeFile(path, '#!/bin/sh\necho "$HOME/data"\n');
  await chmod(path, 0o755);
  return path;
}

test("nothing in the environment moves the app that people use", async () => {
  const path = await engineInside();
  const { homedir } = userInfo();
  expect(release.engine()).toBe(path);
  expect(release.dataDir(path)).toBe(`${homedir}/data`);
  const environment = release.environment(`${homedir}/data`);
  expect(environment).not.toHaveProperty("GOOBER_DATA_DIR");
  // Or the engine would work somewhere else than it said.
  expect(environment.HOME).toBe(homedir);
  expect(release.appearance()).toBe("shown");
  expect(release.devTools).toBe(false);
  expect(release.engineBuild).toBe("this-build");
});

test("only the button that says so ends an engine", async () => {
  const words = { message: "m", detail: "d" };
  for (const [response, restarts] of [
    [0, false],
    [1, true],
  ] as const) {
    answer = response;
    expect(await release.mayRestart(words)).toBe(restarts);
  }
  // Return and Escape are the other one.
  expect(asked[0]).toMatchObject({
    ...words,
    buttons: ["Not now", "Restart the engine"],
    defaultId: 0,
    cancelId: 0,
  });
  asked.length = 0;
  expect(await forTests.mayRestart(words)).toBe(false);
  expect(asked).toEqual([]);
});

test("the one for tests has its own engine and somebody else's directory", async () => {
  const path = await engineInside();
  expect(forTests.engine()).toBe(path);
  expect(forTests.dataDir(path)).toBe(join(dir, "data"));
  expect(forTests.environment("/x").GOOBER_DATA_DIR).toBe("/x");
  expect(forTests.devTools).toBe(false);
  vi.stubEnv("GOOBER_DATA_DIR", "");
  expect(() => forTests.dataDir(path)).toThrow("data_dir_required");
  vi.stubEnv("GOOBER_DATA_DIR", join(userInfo().homedir, "Library/x"));
  expect(() => forTests.dataDir(path)).toThrow("data_dir_is_live");
  expect(development.engine()).toBe("/usr/bin/true");
  expect(development.appearance()).toBe("hidden");
});
