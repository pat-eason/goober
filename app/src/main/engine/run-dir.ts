// Where a running engine is found: its socket and its token.

import { constants, type Stats } from "node:fs";
import { lstat, open } from "node:fs/promises";
import { join } from "node:path";

/** 32 random bytes in hexadecimal. */
const TOKEN = /^[0-9a-f]{64}$/;

export interface RunDir {
  socket: string;
  token: string;
  lock: string;
}

/** The path that the engine holds locked for as long as it runs. */
export const lockPath = (dataDir: string): string =>
  join(dataDir, "run", "lock");

/**
 * Read it now. A token is only good for one engine, so never keep the answer
 * for a later connection.
 *
 * Undefined when there is no engine to be found here. Throws when the directory
 * could have been prepared by somebody else, because whoever listens on that
 * socket is sent the token and everything the user does.
 */
export async function readRunDir(dataDir: string): Promise<RunDir | undefined> {
  const dir = join(dataDir, "run");
  try {
    const found = await lstat(dir);
    if (!found.isDirectory() || !isPrivate(found))
      throw new Error("the run directory is open to others");
    const token = await readToken(join(dir, "token"));
    return { socket: join(dir, "engine.sock"), token, lock: lockPath(dataDir) };
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw err;
  }
}

async function readToken(path: string): Promise<string> {
  const file = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    const found = await file.stat();
    if (!found.isFile() || !isPrivate(found))
      throw new Error("the token file is open to others");
    const bytes = Buffer.alloc(65);
    const { bytesRead } = await file.read(bytes, 0, bytes.length, 0);
    const token = bytes.toString("latin1", 0, bytesRead);
    if (!TOKEN.test(token)) throw new Error("the token file holds no token");
    return token;
  } finally {
    await file.close();
  }
}

const isPrivate = (found: Stats): boolean =>
  found.uid === process.getuid?.() && (found.mode & 0o077) === 0;
