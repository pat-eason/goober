// How the last window looked. The engine keeps what the user has chosen, and a
// new window is there before the engine can be asked, so without this it would
// begin in the standard look and change in front of the user. The page says how
// it looks, and it is written down beside Chromium's own files. Nothing depends
// on it: when it is gone or wrong, a window begins in the standard look.

import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  HIDDEN_CHARACTERS,
  type PaletteColors,
  SETTINGS,
  type SettingInfo,
} from "@goober/protocol";
import type { LastLook } from "../preload/api.ts";

/** The ground of the standard palette. */
export const STANDARD_GROUND = "#101011";

/** While a colour is dragged there are many looks in a second. */
const SETTLE_MS = 200;

const COLOR = /^#[0-9a-f]{6}$/;
const HIDDEN = HIDDEN_CHARACTERS.map(([first, last]) =>
  [first, last].map((it) => `\\u{${it.toString(16)}}`).join("-"),
).join("");
/** The name goes between quotes in a style sheet, and nothing gets out of them. */
const OF_MAC = new RegExp(`^mac:[^"\\\\\\p{Cc}${HIDDEN}]{1,100}$`, "u");
const OWN = [
  "ground",
  "panel",
  "card",
  "raised",
  "edge",
  "ink",
  "ink_soft",
  "track",
  "waiting",
] as const satisfies readonly (keyof PaletteColors)[];

const KEYS = Object.entries(SETTINGS as Record<string, SettingInfo>).filter(
  ([, { group }]) => group === "look",
);

export class LookNote {
  readonly #file: string;
  readonly #log: (line: string) => void;
  #last: LastLook | null;
  #writing: ReturnType<typeof setTimeout> | undefined;

  constructor(profile: string, log: (line: string) => void) {
    this.#file = join(profile, "look.json");
    this.#log = log;
    this.#last = this.#read();
  }

  get last(): LastLook | null {
    return this.#last;
  }

  get ground(): string {
    return this.#last?.ground ?? STANDARD_GROUND;
  }

  /** False when this is no look. */
  keep(value: unknown): boolean {
    const look = readLook(value);
    if (look === undefined) return false;
    this.#last = look;
    this.#writing ??= setTimeout(() => this.flush(), SETTLE_MS);
    return true;
  }

  /** Before the app ends. */
  flush(): void {
    if (this.#writing === undefined) return;
    clearTimeout(this.#writing);
    this.#writing = undefined;
    try {
      // So that there is never half of one.
      const next = `${this.#file}.next`;
      writeFileSync(next, JSON.stringify(this.#last), { mode: 0o600 });
      renameSync(next, this.#file);
    } catch (error) {
      this.#log(`the look was not written down: ${(error as Error).message}`);
    }
  }

  #read(): LastLook | null {
    try {
      return readLook(JSON.parse(readFileSync(this.#file, "utf8"))) ?? null;
    } catch {
      return null;
    }
  }
}

/**
 * It comes from a page or from a file, and goes to a page. So it has names that
 * the engine knows, numbers in their range, colours, and on or off, and nothing
 * else. A setting that this version does not know is left out.
 */
export function readLook(value: unknown): LastLook | undefined {
  if (!isRecord(value) || !isRecord(value.settings)) return undefined;
  const { settings, own, ground } = value;
  if (!isColor(ground)) return undefined;
  const known = KEYS.filter(([key, info]) => fits(info, settings[key]));
  return {
    settings: Object.fromEntries(known.map(([key]) => [key, settings[key]])),
    own: readOwn(own),
    ground,
  };
}

function readOwn(value: unknown): PaletteColors | null {
  if (!isRecord(value) || !OWN.every((name) => isColor(value[name])))
    return null;
  return Object.fromEntries(
    OWN.map((name) => [name, value[name]]),
  ) as PaletteColors;
}

function fits(info: SettingInfo, value: unknown): boolean {
  if (info.type === "name")
    return typeof value === "string" && info.names.includes(value);
  if (info.type === "font")
    return (
      typeof value === "string" &&
      (info.names.includes(value) || OF_MAC.test(value))
    );
  if (info.type === "number")
    return (
      Number.isInteger(value) &&
      (value as number) >= info.min &&
      (value as number) <= info.max
    );
  if (info.type === "switch") return typeof value === "boolean";
  return info.type === "color" && isColor(value);
}

const isColor = (value: unknown): value is string =>
  typeof value === "string" && COLOR.test(value);

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;
