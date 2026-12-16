import { chmod, mkdir, rm, symlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { readRunDir } from "./run-dir.ts";
import { tempDir } from "./testing/stub-engine.ts";

const TOKEN = "0123456789abcdef".repeat(4);
let dir: string;
let token: string;

beforeEach(async () => {
  dir = await tempDir();
  token = join(dir, "run/token");
  await mkdir(join(dir, "run"), { mode: 0o700 });
  await writeFile(token, TOKEN, { mode: 0o600 });
});
afterEach(() => rm(dir, { recursive: true, force: true }));

test("finds the socket and the token", async () => {
  expect(await readRunDir(dir)).toEqual({
    socket: join(dir, "run/engine.sock"),
    token: TOKEN,
    lock: join(dir, "run/lock"),
  });
});

test("nothing there is no engine", async () => {
  await rm(token);
  expect(await readRunDir(dir)).toBeUndefined();
  await rm(join(dir, "run"), { recursive: true });
  expect(await readRunDir(dir)).toBeUndefined();
});

test("a directory or token that others can use is refused", async () => {
  await chmod(token, 0o644);
  await expect(readRunDir(dir)).rejects.toThrow("token file is open");
  await chmod(token, 0o600);
  await chmod(join(dir, "run"), 0o755);
  await expect(readRunDir(dir)).rejects.toThrow("run directory is open");
});

test("a link in place of the directory or the token is refused", async () => {
  await rm(token);
  await writeFile(join(dir, "elsewhere"), TOKEN, { mode: 0o600 });
  await symlink(join(dir, "elsewhere"), token);
  await expect(readRunDir(dir)).rejects.toThrow("ELOOP");
  const other = await tempDir();
  await symlink(join(dir, "run"), join(other, "run"));
  await expect(readRunDir(other)).rejects.toThrow("run directory is open");
  await rm(other, { recursive: true });
});

test("what is no token is refused without being quoted", async () => {
  for (const text of ["", TOKEN.slice(1), `${TOKEN}0`, TOKEN.toUpperCase()]) {
    await writeFile(token, text);
    await expect(readRunDir(dir)).rejects.toThrow(/^the token file holds no/);
  }
});
