// What is in the tabs. Each is drawn once, and stays where it is in the page for
// as long as its tab is open. A move only gives it another place on the screen.

import type { LayoutNode, LayoutTab, Place } from "@goober/protocol";
import { type ReactNode, useEffect, useRef, useState } from "react";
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
}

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
  const rects = new Map<string, Rect>();
  for (const { stack, rect } of panes) {
    const front = frontOf(stack);
    if (front) rects.set(thingOf(front), rect);
  }
  const stays = (thing: string) => {
    const tab = tabs.get(thing);
    return tab && (rects.has(thing) || kindOf(tab.kind)?.keep !== false);
  };
  const now = seen.filter(stays);
  for (const thing of rects.keys()) if (!now.includes(thing)) now.push(thing);
  if (now.length !== seen.length || now.some((it, at) => it !== seen[at]))
    setSeen(now);
  return now.flatMap((thing) => {
    const tab = tabs.get(thing);
    return tab ? [{ tab, thing, rect: rects.get(thing) }] : [];
  });
}

/** The row of tabs is at the top of its pane, and this is below it. */
const boxOf = ({ x, y, width, height }: Rect) => ({
  insetInlineStart: x,
  insetBlockStart: `calc(${y}px + var(--tab-row))`,
  width,
  height: `calc(${height}px - var(--tab-row))`,
});

/** The place of a panel. It has the keyboard until something in it takes it. */
export function PanelFrame({
  id,
  label,
  rect,
  turned,
  use,
  children,
}: {
  id: string;
  label: string;
  rect: Rect | undefined;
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
    <div
      ref={frame}
      className="tab-panel"
      role="tabpanel"
      id={id}
      aria-label={label}
      tabIndex={-1}
      hidden={rect === undefined}
      style={rect && boxOf(rect)}
      onFocus={use}
      onPointerDown={use}
    >
      {children}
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
