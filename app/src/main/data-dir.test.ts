import { mkdir, readFile, rm, symlink } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveDataDir } from "./data-dir.ts";
import { tempDir } from "./engine/testing/stub-engine.ts";

const HOME = "/home/example";
const LIVE = `${HOME}/Library/Application Support`;

const resolve = (dir: string | undefined, packaged = false, home = HOME) =>
  resolveDataDir({
    env: dir === undefined ? {} : { GOOBER_DATA_DIR: dir },
    packaged,
    homes: [home],
    askEngine: () => "/asked/the/engine",
  });

let dir: string;
beforeEach(async () => {
  dir = await tempDir();
});
afterEach(() => rm(dir, { recursive: true, force: true }));

test("a development build has to be told where to work", () => {
  expect(() => resolve(undefined)).toThrow("data_dir_required");
  expect(() => resolve("")).toThrow("data_dir_required");
  expect(() => resolve("tmp/x")).toThrow("data_dir_not_absolute");
  expect(resolve("/tmp/x")).toBe("/tmp/x");
});

test("a development build refuses the live directory however it is written", () => {
  for (const path of [
    LIVE,
    `${LIVE}/Anything`,
    `${LIVE}/anything/run/`,
    `${HOME}/library/application support/anything`,
    `${HOME}/Library/./Application Support/Anything`,
    `${HOME}/Documents/../Library/Application Support/Anything`,
  ])
    expect(() => resolve(path), path).toThrow("data_dir_is_live");
  expect(resolve(`${HOME}/Library-dev`)).toBe(`${HOME}/Library-dev`);
});

test("the live directory is in the Library, where this app refuses to work", async () => {
  // The crate is the only place that names it. If it ever moves, this has to.
  const crate = join(import.meta.dirname, "../../../crates/goober-paths/src");
  const source = await readFile(join(crate, "lib.rs"), "utf8");
  const [, live] = source.match(/home\.join\("(.+)"\)/) ?? [];
  expect(() => resolve(`${HOME}/${live}`)).toThrow("data_dir_is_live");
});

test("a link into the Library is refused, also before the directory exists", async () => {
  await mkdir(join(dir, "home/Library/Some"), { recursive: true });
  await symlink(join(dir, "home/Library/Some"), join(dir, "link"));
  const home = join(dir, "home");
  for (const path of ["link", "link/new", "link/new/deeper"])
    expect(() => resolve(join(dir, path), false, home)).toThrow(
      "data_dir_is_live",
    );
  expect(resolve(join(dir, "new"), false, home)).toBe(join(dir, "new"));
});

test("every home counts, because HOME can be set to anything", () => {
  const from = {
    env: { GOOBER_DATA_DIR: LIVE },
    packaged: false,
    askEngine: () => "",
  };
  expect(() => resolveDataDir({ ...from, homes: ["/tmp/x", HOME] })).toThrow(
    "data_dir_is_live",
  );
  expect(() => resolveDataDir({ ...from, homes: [] })).toThrow("home_unset");
});

test("a packaged app asks its engine, unless it is told", () => {
  expect(resolve(undefined, true)).toBe("/asked/the/engine");
  expect(resolve("/tmp/x", true)).toBe("/tmp/x");
  expect(() => resolve("tmp/x", true)).toThrow("data_dir_not_absolute");
});
