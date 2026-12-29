import {
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SETTINGS, type SettingInfo } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { LastLook } from "../preload/api.ts";
import { charcoal } from "../renderer/shell/tokens/charcoal.ts";
import { LookNote, readLook, STANDARD_GROUND } from "./look.ts";

const OWN = {
  ground: "#0c0f14",
  panel: "#10141b",
  card: "#151a23",
  raised: "#1c222d",
  edge: "#2a3140",
  ink: "#eef0f4",
  ink_soft: "#a2a9b6",
  track: "#5b9cff",
  waiting: "#f0b429",
};
const LOOK: LastLook = {
  settings: {
    "look.palette": "own",
    "look.own_base": "#0c0f14",
    "look.own_track": "#5b9cff",
    "look.size": 16,
    "look.strip": "bottom",
  },
  own: OWN,
  ground: "#0c0f14",
};

let profile: string;
let logged: string[];
const note = () => new LookNote(profile, (line) => logged.push(line));

beforeEach(() => {
  profile = mkdtempSync(join(tmpdir(), "gb-look-"));
  logged = [];
});
afterEach(() => {
  vi.useRealTimers();
  rmSync(profile, { recursive: true, force: true });
});

test("the next window begins with the look of the last one", () => {
  const first = note();
  expect([first.last, first.ground]).toEqual([null, STANDARD_GROUND]);
  expect(first.keep(LOOK)).toBe(true);
  expect([first.last, first.ground]).toEqual([LOOK, "#0c0f14"]);
  first.flush();
  expect(note().last).toEqual(LOOK);
  // Nobody else on this Mac has to read it, and nothing is left beside it.
  expect(statSync(join(profile, "look.json")).mode & 0o777).toBe(0o600);
  expect(readdirSync(profile)).toEqual(["look.json"]);
  expect(logged).toEqual([]);
});

test("a colour that is dragged is written down once", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const kept = note();
  for (const size of [12, 13, 14])
    kept.keep({ ...LOOK, settings: { "look.size": size } });
  expect(readdirSync(profile)).toEqual([]);
  vi.runAllTimers();
  expect(note().last?.settings).toEqual({ "look.size": 14 });
  rmSync(join(profile, "look.json"));
  // Nothing has changed since, so there is nothing to write.
  kept.flush();
  expect(readdirSync(profile)).toEqual([]);
});

test("the standard ground is that of the standard palette", () => {
  expect(STANDARD_GROUND).toBe(charcoal.colors.ground);
});

test("a font of this Mac gets through by its name", () => {
  const settings = {
    "look.font": "inter",
    "look.reading_font": "mac:Avenir Next",
    "look.mono": "mac:PT Mono",
  };
  expect(readLook({ ...LOOK, settings })?.settings).toEqual(settings);
  for (const name of ["a\\", "two\nlines", "zero\u200b", "x".repeat(101)])
    expect(
      readLook({ ...LOOK, settings: { "look.font": `mac:${name}` } })?.settings,
    ).toEqual({});
});

test("only names, numbers and colours that a setting can have get through", () => {
  const settings = {
    "look.palette": "url(https://example.com)",
    "look.own_base": "red",
    "look.own_track": "#5B9CFF",
    "look.font": "Figtree",
    "look.reading_font": 'mac:", serif; x: "',
    "look.mono": "mac:",
    "look.size": 99,
    "look.mono_size": 12.5,
    "look.strip": "bottom",
    "look.names": ["icons"],
    "look.home_scene": "off",
    "look.home_animate": "false",
    "look.waiting_still": 1,
    "limits.daily_stop": "off",
    constructor: "x",
  };
  const read = readLook({ ...LOOK, settings, more: "than this" });
  expect(read).toEqual({
    settings: { "look.strip": "bottom" },
    own: OWN,
    ground: "#0c0f14",
  });
});

test("own colours are all there or none of them", () => {
  const { track: _, ...some } = OWN;
  for (const own of [undefined, null, "x", some, { ...OWN, ink: "white" }])
    expect(readLook({ ...LOOK, own })?.own).toBeNull();
  expect(readLook({ ...LOOK, own: { ...OWN, more: "#000000" } })?.own).toEqual(
    OWN,
  );
});

test("what is no look is not kept, and a broken file is none", () => {
  const kept = note();
  for (const value of [
    undefined,
    null,
    7,
    "{}",
    [],
    {},
    { ...LOOK, settings: null },
    { ...LOOK, ground: "white" },
    { ...LOOK, ground: undefined },
  ])
    expect(kept.keep(value)).toBe(false);
  kept.flush();
  expect(readdirSync(profile)).toEqual([]);
  for (const text of ["", "{", "null", '{"settings":{}}']) {
    writeFileSync(join(profile, "look.json"), text);
    expect(note().last).toBeNull();
  }
});

test("a disk that refuses costs nothing but the note", () => {
  rmSync(profile, { recursive: true });
  const kept = note();
  kept.keep(LOOK);
  kept.flush();
  expect(kept.last).toEqual(LOOK);
  expect(logged).toHaveLength(1);
});

test("every setting of the look can be written down", () => {
  const settings = Object.fromEntries(
    Object.entries(SETTINGS as Record<string, SettingInfo>).flatMap(
      ([key, info]) =>
        info.group === "look" && "default" in info ? [[key, info.default]] : [],
    ),
  );
  expect(Object.keys(settings).length).toBeGreaterThan(9);
  const kept = note();
  kept.keep({ ...LOOK, settings });
  kept.flush();
  const { settings: read } = JSON.parse(
    readFileSync(join(profile, "look.json"), "utf8"),
  );
  expect(read).toEqual(settings);
});
