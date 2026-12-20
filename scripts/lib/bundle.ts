// Reads a packaged app without starting it: the fuses in Electron's program, and
// the archive with the app's own code.

import { createHash } from "node:crypto";
import { closeSync, openSync, readFileSync, readSync } from "node:fs";
import { join } from "node:path";

/** Where the fuses are, as Electron documents it. */
const SENTINEL = "dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX";

/** In their order in version 1 of the fuses. */
export const FUSES = [
  "runAsNode",
  "enableCookieEncryption",
  "enableNodeOptionsEnvironmentVariable",
  "enableNodeCliInspectArguments",
  "enableEmbeddedAsarIntegrityValidation",
  "onlyLoadAppFromAsar",
  "loadBrowserProcessSpecificV8Snapshot",
  "grantFileProtocolExtraPrivileges",
] as const;

const STATES: Readonly<Record<string, boolean | undefined>> = {
  "0": false,
  "1": true,
};

/** Undefined for one that this Electron doesn't have any more. */
export type Fuses = Record<string, boolean | undefined>;

/** Throws when they can't be read, or when there is one that nobody knows. */
export function readFuses(app: string): Fuses {
  const framework =
    "Contents/Frameworks/Electron Framework.framework/Electron Framework";
  const program = readFileSync(join(app, framework));
  const at = program.indexOf(SENTINEL);
  if (at < 0) throw new Error("there are no fuses in this program");
  if (program.indexOf(SENTINEL, at + 1) >= 0)
    throw new Error("there are fuses for two architectures");
  const [version, count = 0] = program.subarray(at + SENTINEL.length);
  if (version !== 1) throw new Error(`fuses of version ${version}`);
  const start = at + SENTINEL.length + 2;
  const wire = program.toString("latin1", start, start + count);
  const fuses: Fuses = {};
  for (const [index, state] of [...wire].entries())
    fuses[FUSES[index] ?? `number ${index + 1}`] = STATES[state];
  return fuses;
}

interface Entry {
  files?: Record<string, Entry>;
  size?: number;
  offset?: string;
}

export interface Archive {
  /** Of its list of files, which has the hash of each. */
  hash: string;
  /** Every file in it, by path. */
  files: Map<string, Buffer>;
}

export function readArchive(app: string): Archive {
  const path = join(app, "Contents/Resources/app.asar");
  const file = openSync(path, "r");
  const part = (length: number, position: number): Buffer => {
    const bytes = Buffer.alloc(length);
    readSync(file, bytes, 0, length, position);
    return bytes;
  };
  const sizes = part(16, 0);
  const listSize = sizes.readUInt32LE(4);
  const list = part(sizes.readUInt32LE(12), 16).toString("utf8");
  const files = new Map<string, Buffer>();
  const walk = ({ files: inside = {} }: Entry, under: string): void => {
    for (const [name, entry] of Object.entries(inside)) {
      const at = `${under}${name}`;
      if (entry.files) walk(entry, `${at}/`);
      else
        files.set(
          at,
          part(entry.size ?? 0, 8 + listSize + Number(entry.offset)),
        );
    }
  };
  walk(JSON.parse(list), "");
  closeSync(file);
  return { hash: createHash("sha256").update(list).digest("hex"), files };
}
