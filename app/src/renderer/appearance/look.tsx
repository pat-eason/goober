// How the whole app looks: what the user has chosen, put into the tokens that
// everything is drawn with. A change is there at once, and nothing is loaded
// again. The settings are the engine's. Until it has answered, a window looks
// like the last one did.

import {
  type PaletteCheck,
  type PaletteColors,
  SETTINGS,
  type SettingValues,
} from "@goober/protocol";
import { useEffect, useLayoutEffect, useMemo, useState } from "react";
import { create } from "zustand";
import { keysOf, useAll, usePhase } from "../nav/data/workspace.ts";
import { call, useEngineStatus } from "../shell/engine.ts";
import { applyLayout, applySidebarWidth } from "../shell/layout/layout.ts";
import { charcoal } from "../shell/tokens/charcoal.ts";
import { applyFonts } from "../shell/tokens/fonts.ts";
import { applyPalette, type Palette } from "../shell/tokens/palette.ts";
import { ownPalette, PALETTES } from "./tokens/palettes.ts";

/** Those of the group `look`. */
export type LookKey = Extract<keyof SettingValues, `look.${string}`>;
export type Look = Pick<SettingValues, LookKey>;
export type OwnKey = "look.own_base" | "look.own_track";

const KEYS = keysOf("look") as LookKey[];

/** What "Back to the standard look" leads to. */
export const STANDARD = Object.fromEntries(
  KEYS.map((key) => [key, SETTINGS[key].default]),
) as unknown as Look;

/** What shows although the engine does not have it, or not yet. */
interface Ahead {
  /** The standard look, whatever is stored. */
  standard: boolean;
  /** Colours that the user is still choosing. */
  own: Partial<Pick<Look, OwnKey>>;
}

/** Only change.ts sets it. */
export const useAhead = create<Ahead>()(() => ({ standard: false, own: {} }));

const last = window.goober.lastLook();
const FIRST: Look = { ...STANDARD, ...last?.settings };

export function useLook(): Look {
  const isKnown = usePhase() === "ready";
  const stored = useAll("settings");
  const { standard, own } = useAhead();
  return useMemo(() => {
    if (standard) return STANDARD;
    if (!isKnown) return FIRST;
    const look = KEYS.map((key) => [key, stored.get(key) ?? STANDARD[key]]);
    return same({ ...(Object.fromEntries(look) as Look), ...own });
  }, [standard, isKnown, stored, own]);
}

/** Other settings change too, and then nothing has to be drawn again. */
let latest = FIRST;
function same(look: Look): Look {
  if (KEYS.some((key) => look[key] !== latest[key])) latest = look;
  return latest;
}

// The user's own palette ----------------------------------------------------------

/** A colour goes through many others while it is dragged. */
const MOST_CHECKS = 32;
const RETRY_MS = 1_000;
const pairOf = (look: Look) =>
  `${look["look.own_base"]} ${look["look.own_track"]}`;

const useChecks = create<ReadonlyMap<string, PaletteCheck>>()(() => new Map());

/**
 * What the engine makes of the user's own two colours, and what of it is hard
 * to read. Undefined until it has said so.
 */
export function useOwnCheck(
  look: Look,
  wanted: boolean,
): PaletteCheck | undefined {
  const { "look.own_base": base, "look.own_track": track } = look;
  const pair = pairOf(look);
  const checks = useChecks();
  const isConnected = useEngineStatus().state === "connected";
  const isMissing = wanted && isConnected && !checks.has(pair);
  const [tries, setTries] = useState(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: each is a new try.
  useEffect(() => {
    if (!isMissing) return;
    let later: ReturnType<typeof setTimeout> | undefined;
    let isOver = false;
    call("settings.check_palette", { base, track }).then(
      (check) => {
        const recent = [...useChecks.getState()].slice(1 - MOST_CHECKS);
        useChecks.setState(new Map([...recent, [pair, check]]), true);
      },
      () => {
        if (!isOver) later = setTimeout(() => setTries(tries + 1), RETRY_MS);
      },
    );
    return () => {
      isOver = true;
      clearTimeout(later);
    };
  }, [isMissing, pair, tries]);
  return checks.get(pair);
}

/** Those that the last window had serve for as long as they are of these two. */
function colorsOf(
  look: Look,
  check: PaletteCheck | undefined,
): PaletteColors | null {
  if (check) return check.colors;
  return last && pairOf(look) === pairOf(FIRST) ? last.own : null;
}

/** Undefined while nobody has said yet what the user's own is like. */
function paletteOf(look: Look, own: PaletteColors | null): Palette | undefined {
  const name = look["look.palette"];
  if (name !== "own") return PALETTES[name];
  return own === null ? undefined : ownPalette(own);
}

// Into the page --------------------------------------------------------------------

/** From one line to the next, in heights of the text. */
const READING_LINES: Record<Look["look.reading_lines"], number> = {
  tight: 1.4,
  normal: 1.55,
  loose: 1.75,
};

/**
 * A terminal can't be tighter than its letters are high: what a program draws with
 * lines would lose some of them.
 */
const CODE_LINES: Record<
  Look["look.mono_lines"],
  { text: number; terminal: number }
> = {
  tight: { text: 1.25, terminal: 1 },
  normal: { text: 1.45, terminal: 1 },
  loose: { text: 1.7, terminal: 1.2 },
};

function applyRest(look: Look): void {
  applyFonts(look);
  const { style } = document.documentElement;
  const scale = look["look.size"] / STANDARD["look.size"];
  style.setProperty("--text-scale", String(scale));
  style.setProperty("--reading-size", String(look["look.reading_size"]));
  style.setProperty("--code-size", String(look["look.mono_size"]));
  const code = CODE_LINES[look["look.mono_lines"]];
  style.setProperty(
    "--line-reading",
    String(READING_LINES[look["look.reading_lines"]]),
  );
  style.setProperty("--line-code", String(code.text));
  style.setProperty("--line-terminal", String(code.terminal));
  applyLayout({
    strip: look["look.strip"],
    names: look["look.names"] === "icons" ? "icons" : "names",
    sessionSide: look["look.session_side"],
    space: look["look.space"],
  });
  applySidebarWidth(look["look.sidebar_width"]);
}

/** Before anything is drawn, so that nothing is seen in another look. */
export function applyFirstLook(): void {
  applyPalette(paletteOf(FIRST, colorsOf(FIRST, undefined)) ?? charcoal);
  applyRest(FIRST);
}

/**
 * Larger text makes everything above longer. What the user has just used stays
 * where it is all the same, because the pointer is still on it.
 */
function inPlace(change: () => void): void {
  const used = document.activeElement?.closest("[data-setting-id]");
  const top = () => used?.getBoundingClientRect().top ?? 0;
  const before = top();
  change();
  used?.closest(".screen")?.scrollBy({ top: top() - before });
}

/** Keeps the page as the settings say. It draws nothing itself. */
export function Appearance() {
  const look = useLook();
  const { standard } = useAhead();
  const isKnown = usePhase() === "ready" || standard;
  const isOwn = look["look.palette"] === "own";
  const check = useOwnCheck(look, isOwn);
  const own = isOwn ? colorsOf(look, check) : null;
  const palette = useMemo(() => paletteOf(look, own), [look, own]);

  useLayoutEffect(() => inPlace(() => applyRest(look)), [look]);
  useLayoutEffect(() => {
    // Until the engine has worked it out, the one before stays.
    if (palette) applyPalette(palette);
  }, [palette]);
  useEffect(() => {
    if (!palette || !isKnown) return;
    const { ground } = palette.colors;
    window.goober.keepLook({ settings: look, own, ground });
  }, [look, own, palette, isKnown]);
  return null;
}
