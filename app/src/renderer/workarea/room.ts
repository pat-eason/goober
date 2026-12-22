// How much room there is, for the whole area and for a terminal in it.

import {
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useState,
} from "react";
import { sizeIn } from "../terminal/emulator/view.ts";
import type { RoomIn } from "./data/areas.ts";
import { placePanes, type Rect } from "./layout/panes.ts";

/** Pixels. With less than this nobody can work in two panes. */
export const LEAST_WIDTH = 640;
/** The rest of the window has another form below this: see shell.css. */
const NARROW_WINDOW = "(width < 860px)";

const roomOf = ({ clientWidth, clientHeight }: HTMLElement): Rect => ({
  x: 0,
  y: 0,
  width: clientWidth,
  height: clientHeight,
});

/** Undefined until the page has it. */
export function useRoom(
  section: RefObject<HTMLElement | null>,
): Rect | undefined {
  const [room, setRoom] = useState<Rect>();
  useLayoutEffect(() => {
    const it = section.current;
    if (it === null) return;
    const read = () => {
      const next = roomOf(it);
      setRoom((now) =>
        now?.width === next.width && now.height === next.height ? now : next,
      );
    };
    read();
    const sizes = new ResizeObserver(read);
    sizes.observe(it);
    return () => sizes.disconnect();
  }, [section]);
  return room;
}

/** Whether there is room for one pane only. */
export function useIsNarrow(room: Rect | undefined): boolean {
  const [query] = useState(() => window.matchMedia(NARROW_WINDOW));
  const [isNarrow, setNarrow] = useState(query.matches);
  useEffect(() => {
    const changed = () => setNarrow(query.matches);
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  }, [query]);
  return isNarrow || (room !== undefined && room.width < LEAST_WIDTH);
}

const both = (one: string, other: string): number =>
  Number.parseFloat(one) + Number.parseFloat(other);

/**
 * What a terminal leaves free around itself. It is the same for all of them, so
 * where there is none, one that nobody sees is asked.
 */
function roomAround(it: HTMLElement): { width: number; height: number } {
  const found = it.querySelector(".terminal-well");
  const well = found ?? it.appendChild(document.createElement("div"));
  if (found === null) {
    well.className = "terminal-well";
    well.toggleAttribute("hidden", true);
  }
  const style = getComputedStyle(well);
  const around = {
    width: both(style.marginInlineStart, style.marginInlineEnd),
    height: both(style.marginBlockStart, style.marginBlockEnd),
  };
  if (found === null) well.remove();
  return around;
}

export function useRoomIn(
  section: RefObject<HTMLElement | null>,
  isNarrow: boolean,
): RoomIn {
  return useCallback(
    ({ layout, stack }) => {
      const it = section.current;
      if (it === null) return undefined;
      const room = roomOf(it);
      const pane = isNarrow ? room : placePanes(layout, room).panes.get(stack);
      const row = it.querySelector<HTMLElement>(".tab-bar")?.offsetHeight ?? 0;
      const around = roomAround(it);
      return (
        pane &&
        sizeIn(pane.width - around.width, pane.height - row - around.height)
      );
    },
    [section, isNarrow],
  );
}
