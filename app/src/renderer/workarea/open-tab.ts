// Opening a tab. Every screen that opens one does it here, and only because of
// something that the user did: a click, a key, or a command that they gave.
// Nothing that a program, an agent or an event does may lead here. A test looks
// at who calls this.
//
//   openTab("plan", session);                         in the pane in use
//   openTab("coding_run", run, { beside: planTab });  to the right of a tab
//
// Everything has one tab at most. So one that is open already is brought to the
// front, wherever it is, and nothing else moves.

import { LAYOUT_LIMITS, type LayoutTab, type TabKind } from "@goober/protocol";
import { type Area, LayoutRefused } from "./data/area.ts";
import { areaOnDisplay } from "./data/areas.ts";
import { newId, newIds } from "./data/ids.ts";
import { type Opened, openIn, type Where } from "./layout/open.ts";
import { layoutOf } from "./layout/plan-drop.ts";
import { showInTab } from "./layout/seen.ts";
import { tabFor, tabsOf } from "./layout/tree.ts";

/**
 * - `pane_in_use`: the last tab of the pane that the user is in.
 * - `behind`: the same, and what they have in front of them stays there. For what
 *   comes while they write something.
 * - `split_right`, `split_below`: a new pane beside that one.
 * - `in_place_of`: where this tab is, which goes.
 * - `beside`: to the right of the pane with this tab. In a pane that is there
 *   already it comes behind the tab that is shown.
 */
export type OpenWhere =
  | "pane_in_use"
  | "behind"
  | "split_right"
  | "split_below"
  | { in_place_of: string }
  | { beside: string };

export interface OpenOptions {
  /** Which area. Left out, it is the one on display. */
  area?: Area | undefined;
  /**
   * Take the keyboard there. Leave it out for what comes `beside`: the user may
   * be typing somewhere else.
   */
  keyboard?: boolean;
  /**
   * Leave what is shown where it is, also where there is room for one pane only.
   * For whoever says in words that the tab is there.
   */
  behind?: boolean;
  /** Which folder a file is in and how it is shown. Only a file has them. */
  flags?: LayoutTab["flags"];
}

/** Resolves once the tab is there and stored. Rejects when it is not. */
export async function openTab(
  kind: TabKind,
  ref: string,
  where: OpenWhere = "pane_in_use",
  {
    area = areaOnDisplay(),
    keyboard = where !== "behind" &&
      !(typeof where === "object" && "beside" in where),
    behind = where === "behind",
    flags = null,
  }: OpenOptions = {},
): Promise<void> {
  if (area === undefined) throw new Error("no work area is on display");
  const tab = { id: newId(), kind, ref, flags };
  const ids = newIds();
  const at = placeFor(where, area);
  await area.together(() => {
    const done = area.change((now) => layoutOf(openIn(now, tab, at, ids)), {
      again: true,
    });
    const { layout } = area.state();
    const shown = layout && tabFor(layout, tab);
    // In a narrow window there is one pane, and what was asked for is seen.
    const isSeen = keyboard || (area.state().isNarrow && !behind);
    if (shown === undefined || !isSeen) return done;
    return Promise.all([done, area.goTo(shown.id, keyboard)]);
  });
}

/**
 * Show another one of its kind in a tab that is there, as a link does in a
 * page. If that has a tab of its own, the user is taken there instead. Resolves
 * once it is stored.
 */
export async function turnTab(
  id: string,
  to: Pick<LayoutTab, "kind" | "ref">,
  area: Area,
): Promise<void> {
  await area.together(() => {
    const done = area.change((now) => showInTab(now, id, to), { again: true });
    const { layout } = area.state();
    const shown = layout && tabFor(layout, to);
    if (shown === undefined) return done;
    return Promise.all([done, area.goTo(shown.id, true)]);
  });
}

function placeFor(where: OpenWhere, area: Area): Where {
  const { inUse: stack } = area.state();
  if (where === "pane_in_use") return { in: "pane", stack };
  if (where === "behind") return { in: "pane", stack, behind: true };
  if (where === "split_right") return { in: "split", stack, side: "right" };
  if (where === "split_below") return { in: "split", stack, side: "bottom" };
  if ("beside" in where) return { in: "beside", tab: where.beside };
  return { in: "place_of", tab: where.in_place_of };
}

const PROGRAMS: ReadonlySet<TabKind> = new Set(["terminal", "coding_run"]);

/**
 * Whether there is room for one more, before a program is started that would
 * have no tab. It throws what the engine would say.
 */
export function checkRoom(area: Area, kind: TabKind): void {
  const { layout } = area.state();
  const tabs = layout === undefined ? [] : tabsOf(layout);
  if (tabs.length >= LAYOUT_LIMITS.tabs)
    throw new LayoutRefused("layout_too_many_tabs");
  const programs = tabs.filter((tab) => PROGRAMS.has(tab.kind));
  if (PROGRAMS.has(kind) && programs.length >= LAYOUT_LIMITS.programs)
    throw new LayoutRefused("layout_too_many_programs");
}

/**
 * What would come of opening one there, with a tab that is only made up. It
 * throws as well when a pane cannot be split any further.
 */
export function planOpening(
  area: Area,
  where: OpenWhere,
): Omit<Opened, "tab"> | undefined {
  const { layout } = area.state();
  if (layout === undefined) return undefined;
  const tab = { id: newId(), kind: "file", ref: "", flags: null } as const;
  const made = openIn(layout, tab, placeFor(where, area), newIds());
  if ("refused" in made) throw new LayoutRefused(made.refused);
  return made;
}
