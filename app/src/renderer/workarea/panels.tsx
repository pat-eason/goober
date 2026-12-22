// What is in the tabs. Each is drawn once, and stays where it is in the page for
// as long as its tab is open. A move only gives it another place on the screen.

import type { LayoutNode, LayoutTab, Place } from "@goober/protocol";
import {
  type CSSProperties,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";
import { kindOf } from "./kinds/kinds.ts";
import type { Rect } from "./layout/panes.ts";
import type { ShownPane } from "./layout/shown.ts";
import { frontOf, tabsOf, thingOf } from "./layout/tree.ts";
import type { DrawnTab } from "./tab-row.tsx";

interface ShownPanel {
  tab: LayoutTab;
  thing: string;
  /** Undefined while another tab is in front of it. */
  rect: Rect | undefined;
  /** Which pane it is in, counted as they are shown. */
  at: number;
}

/**
 * When it is the turn of a part of the area for whoever goes through it with the
 * Tab key: the row of the first pane, what is in it, the next row, and so on.
 */
export const turnOf = (pane: number, part: "row" | "panel") =>
  ({ "--turn": 2 * pane + (part === "row" ? 1 : 2) }) as CSSProperties;
/** After all panes. */
export const LAST_TURN = { "--turn": 1_000 } as CSSProperties;

/**
 * Those that were shown so far, always in the order in which they came, because
 * the browser starts some things anew when they get another place in the page.
 * The others are not made before somebody looks at them.
 */
export function usePanels(
  layout: LayoutNode,
  panes: readonly ShownPane[],
): ShownPanel[] {
  const [seen, setSeen] = useState<readonly string[]>([]);
  const tabs = new Map(tabsOf(layout).map((tab) => [thingOf(tab), tab]));
  const fronts = new Map<string, Pick<ShownPanel, "rect" | "at">>();
  for (const [at, { stack, rect }] of panes.entries()) {
    const front = frontOf(stack);
    if (front) fronts.set(thingOf(front), { rect, at });
  }
  const stays = (thing: string) => {
    const tab = tabs.get(thing);
    return tab && (fronts.has(thing) || kindOf(tab.kind)?.keep !== false);
  };
  const now = seen.filter(stays);
  for (const thing of fronts.keys()) if (!now.includes(thing)) now.push(thing);
  if (now.length !== seen.length || now.some((it, at) => it !== seen[at]))
    setSeen(now);
  return now.flatMap((thing) => {
    const tab = tabs.get(thing);
    const { rect, at = 0 } = fronts.get(thing) ?? {};
    return tab ? [{ tab, thing, rect, at }] : [];
  });
}

/**
 * How often the user has turned to each panel since it is on the page. One that
 * comes back can have been turned to before that, and that is over: it would
 * take the keyboard from whoever types somewhere else.
 */
export function useTurns(
  turned: Readonly<Record<string, number>>,
  panels: readonly ShownPanel[],
): (thing: string) => number {
  /** As it was when the page was last drawn. */
  const last = useRef(turned);
  const bases = useRef<ReadonlyMap<string, number>>(new Map());
  const now = new Map(
    panels.map(({ thing }) => [
      thing,
      bases.current.get(thing) ?? last.current[thing] ?? 0,
    ]),
  );
  useEffect(() => {
    last.current = turned;
    bases.current = now;
  });
  return (thing) => (turned[thing] ?? 0) - (now.get(thing) ?? 0);
}

/** The row of tabs is at the top of its pane, and this is below it. */
const boxOf = ({ x, y, width, height }: Rect) => ({
  marginInlineStart: x,
  marginBlockStart: `calc(${y}px + var(--tab-row))`,
  width,
  height: `calc(${height}px - var(--tab-row))`,
});

/** The place of a panel. It has the keyboard until something in it takes it. */
export function PanelFrame({
  id,
  label,
  rect,
  at,
  turned,
  use,
  children,
}: {
  id: string;
  label: string;
  rect: Rect | undefined;
  at: number;
  /** Each time this grows, the keyboard comes here. */
  turned: number;
  /** The user is in it. */
  use: () => void;
  children: ReactNode;
}) {
  const frame = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const it = frame.current;
    if (turned > 0 && !it?.contains(document.activeElement)) it?.focus();
  }, [turned]);
  return (
    // What has a turn and a negative `tabIndex` is left out with all that is in
    // it, so there are two.
    <div
      className="work-panel"
      hidden={rect === undefined}
      style={rect && { ...boxOf(rect), ...turnOf(at, "panel") }}
    >
      <div
        ref={frame}
        className="tab-panel"
        role="tabpanel"
        id={id}
        aria-label={label}
        tabIndex={-1}
        onFocus={use}
        onPointerDown={use}
      >
        {children}
      </div>
    </div>
  );
}

export function Panel({
  each: { tab, facts },
  ...rest
}: {
  each: DrawnTab;
  place: Place;
  project: string | undefined;
  shown: boolean;
  held: boolean;
  turned: number;
  close: (() => void) | undefined;
}) {
  const Shown = kindOf(tab.kind)?.Panel;
  if (Shown === undefined)
    return (
      <p className="empty">
        This version of Goober can't show what is in this tab. A newer one can.
      </p>
    );
  return <Shown id={tab.ref} facts={facts} {...rest} />;
}
