// The arrangements that this window has asked for, each kept as in area.ts, and
// what the engine says about them.

import type {
  Drawer,
  LayoutNode,
  Place,
  WorkLayout,
  WorkLayoutChanged,
} from "@goober/protocol";
import { useEffect, useSyncExternalStore } from "react";
import { learn } from "../../files/data/known.ts";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { Area, type AreaState, placeKey } from "./area.ts";

/** Which files it has tabs of is known before those are drawn. */
const learned = async (answer: Promise<WorkLayout>): Promise<WorkLayout> => {
  const now = await answer;
  learn(now.files);
  return now;
};

const engine = {
  get: (place: Place) => learned(call("work_layout.get", { place })),
  set: (place: Place, layout: LayoutNode, base: number, drawer?: Drawer) =>
    learned(
      call("work_layout.set", {
        place,
        layout,
        ...(drawer && { drawer }),
        base_version: base,
      }),
    ),
};

const areas = new Map<string, Area>();

/** There is one for each place, for as long as the window is there. */
export function areaOf(place: Place): Area {
  const key = placeKey(place);
  const area = areas.get(key) ?? new Area(place, engine);
  areas.set(key, area);
  return area;
}

listen((message) => {
  if (message.push === "live" && message.kind === "work_layout.changed") {
    const { place, version } = message.payload as WorkLayoutChanged;
    areas.get(placeKey(place))?.heard(version);
  }
  // Whatever was said before that was not heard here.
  if (message.push === "subscribed")
    for (const area of areas.values()) area.refresh();
  if (message.push === "event" && message.kind === "session.purged")
    areas.get(placeKey({ session: message.entity_id }))?.refresh();
});

export function useArea(place: Place): { area: Area; state: AreaState } {
  const area = areaOf(place);
  const state = useSyncExternalStore(area.watch, area.state, area.state);
  // Nobody listened for it while it was not on display.
  useEffect(() => area.refresh(), [area]);
  return { area, state };
}

/** How many characters a terminal in this pane of this layout has room for. */
export type RoomIn = (at: {
  layout: LayoutNode;
  stack: string;
}) => { cols: number; rows: number } | undefined;

/**
 * The one on display, if there is one. A tab that is opened from outside of it
 * goes there.
 */
let onDisplay: { area: Area; roomIn: RoomIn } | undefined;

export const areaOnDisplay = (): Area | undefined => onDisplay?.area;

/** Undefined while nobody can say. */
export const roomOnDisplay = (area: Area, at: Parameters<RoomIn>[0]) =>
  onDisplay?.area === area ? onDisplay.roomIn(at) : undefined;

export function useOnDisplay(area: Area, roomIn: RoomIn): void {
  useEffect(() => {
    const mine = { area, roomIn };
    onDisplay = mine;
    return () => {
      if (onDisplay === mine) onDisplay = undefined;
    };
  }, [area, roomIn]);
}
