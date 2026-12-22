// Dragging a tab, or a whole pane by the empty part of its row, to another place.
//
// - Only the hand of the user starts it: a pointer that is pressed on a tab and
//   then moved. A file or a text that comes from another app is no pointer, and
//   neither is an event that a script has made. The page takes no drops at all.
// - A few pixels are a click, and do what a click does.
// - Until somebody lets go nothing is changed: no layout is stored and no program
//   hears of anything. Escape, a lost pointer and letting go elsewhere end it, and
//   then everything is as it was.

import type { LayoutTab } from "@goober/protocol";
import {
  type PointerEvent as PressEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";
import { announce } from "../../settings/parts/messages.ts";
import { newIds } from "../data/ids.ts";
import { actionOf } from "../keys.ts";
import { KindIcon } from "../kinds/icon.tsx";
import type { Rect } from "../layout/panes.ts";
import type { Move, Moved, NewIds, Spot } from "../layout/plan-drop.ts";
import type { ShownPane } from "../layout/shown.ts";
import { frontOf, stackOf, stackWith } from "../layout/tree.ts";
import { StateMark } from "../state-mark.tsx";
import {
  type Ground,
  isSameSpot,
  nextSpot,
  type Point,
  planFor,
  STARTS_AFTER,
  sidesFor,
} from "./places.ts";
import { Preview, type PreviewProps } from "./preview.tsx";
import { isUndoKey } from "./undo.ts";
import { capital, isolated, movedWords, NO_PLAN, spotWords } from "./words.ts";
import "./drag.css";

/** In pixels of the window. */
type OnPage = Pick<PointerEvent, "clientX" | "clientY">;

/** What has left its place, and the pointer that has it. */
export interface Held {
  what: Moved;
  /** For all of the drag, so that what is stored is what was shown. */
  ids: NewIds;
  pointer: number;
  at: OnPage;
}

/** Take hold of something. It is on its way once the pointer has moved. */
export type Grab = (what: Moved, event: PressEvent) => void;

export function useGrab(begin: (held: Held) => void): Grab {
  const waiting = useRef<AbortController>(undefined);
  useEffect(() => () => waiting.current?.abort(), []);
  return (what, { nativeEvent: press }) => {
    waiting.current?.abort();
    // With Control it is the other button of the mouse.
    const isPlain = press.button === 0 && !press.ctrlKey;
    if (!press.isTrusted || !press.isPrimary || !isPlain) return;
    const over = new AbortController();
    waiting.current = over;
    const listen = { capture: true, signal: over.signal };
    const stop = () => over.abort();
    window.addEventListener("pointerup", stop, listen);
    window.addEventListener("pointercancel", stop, listen);
    window.addEventListener(
      "pointermove",
      (event) => {
        const { isTrusted, pointerId, clientX, clientY } = event;
        if (!isTrusted || pointerId !== press.pointerId) return;
        // It was let go of where nobody could hear it.
        if ((event.buttons & 1) === 0) return stop();
        const way = Math.hypot(
          clientX - press.clientX,
          clientY - press.clientY,
        );
        if (way < STARTS_AFTER) return;
        stop();
        const at = { clientX, clientY };
        // At once, because the pointer can be let go of in the next moment.
        flushSync(() => begin({ what, ids: newIds(), pointer: pointerId, at }));
      },
      listen,
    );
  };
}

/** The press that a drag began with ends in a click, which means nothing. */
function ignoreClick(isPressed: boolean): void {
  const over = new AbortController();
  const listen = { capture: true, signal: over.signal };
  window.addEventListener(
    "click",
    (event) => {
      event.preventDefault();
      event.stopImmediatePropagation();
    },
    listen,
  );
  // The click comes together with the pointer that goes up. That can happen where
  // nobody hears it, and then the next press is a new one.
  const soon = () => setTimeout(() => over.abort());
  if (!isPressed) soon();
  window.addEventListener("pointerup", soon, listen);
  window.addEventListener("pointerdown", () => over.abort(), listen);
}

/** Where everything is on the page. */
function groundOf(
  section: HTMLElement,
  panes: readonly ShownPane[],
  room: Rect,
  isFilled: boolean,
): Ground {
  const rows = new Map(
    [...section.querySelectorAll<HTMLElement>(".work-row")].map((row) => [
      row.dataset.stack,
      row,
    ]),
  );
  const { x, y } = originOf(section);
  return {
    room,
    window: { x: -x, y: -y, width: innerWidth, height: innerHeight },
    row: section.querySelector<HTMLElement>(".tab-bar")?.offsetHeight ?? 0,
    isFilled,
    panes: panes.map(({ stack: { id }, rect }) => {
      const tabs = rows.get(id)?.querySelectorAll<HTMLElement>(".tab") ?? [];
      const marks = [...tabs].map((tab) => ({
        id: tab.dataset.tab ?? "",
        start: rect.x + tab.offsetLeft,
        width: tab.offsetWidth,
      }));
      return { id, rect, tabs: marks };
    }),
  };
}

const originOf = (section: HTMLElement): Point => {
  const { left, top } = section.getBoundingClientRect();
  return { x: left, y: top };
};

/** It is there while something is dragged, and never at any other time. */
export function DragLayer({
  held: { what, ids, pointer, at },
  section,
  nameOf,
  showAll,
  drop,
  cancel,
  ...view
}: PreviewProps & {
  held: Held;
  section: RefObject<HTMLElement | null>;
  nameOf: (tab: LayoutTab) => string;
  /** Show the panes that are behind the one that fills the area. */
  showAll: () => void;
  /** The user has let go where this makes a difference. */
  drop: (move: Move) => void;
  /** It goes back to where it was. */
  cancel: () => void;
}) {
  const { layout, panes, room, isFilled, draw } = view;
  const [to, setTo] = useState<Spot>();
  const spot = useRef<Spot>(undefined);
  const point = useRef(at);
  const ground = useRef<Ground>(undefined);
  const chip = useRef<HTMLDivElement>(null);

  const aim = () => {
    const it = section.current;
    if (it === null) return;
    ground.current ??= groundOf(it, panes, room, isFilled);
    const { clientX, clientY } = point.current;
    if (chip.current) follow(chip.current, point.current);
    const { x, y } = originOf(it);
    const here = { x: clientX - x, y: clientY - y };
    const next = nextSpot(ground.current, what, here, spot.current);
    // Whoever wants to go further than its own row has to see where to.
    const isInside = it.contains(document.elementFromPoint(clientX, clientY));
    if (isFilled && next === undefined && isInside) showAll();
    if (isSameSpot(next, spot.current)) return;
    spot.current = next;
    setTo(next);
  };
  const letGo = () => {
    const to = spot.current;
    const move = to && { what, to, ids };
    if (move && typeof planFor(layout, move, room) !== "string") drop(move);
    else cancel();
  };
  const now = useRef({ aim, letGo, cancel });
  now.current = { aim, letGo, cancel };

  // biome-ignore lint/correctness/useExhaustiveDependencies: one pointer, from here until it is let go of.
  useLayoutEffect(() => {
    const it = section.current;
    const over = new AbortController();
    const end = (how: "letGo" | "cancel", isPressed: boolean) => {
      if (over.signal.aborted) return;
      over.abort();
      if (it?.hasPointerCapture(pointer)) it.releasePointerCapture(pointer);
      ignoreClick(isPressed);
      now.current[how]();
    };
    const listen = <K extends keyof WindowEventMap>(
      name: K,
      heard: (event: WindowEventMap[K]) => void,
    ) =>
      window.addEventListener(name, heard, {
        capture: true,
        signal: over.signal,
      });
    const isIt = (event: PointerEvent) =>
      event.isTrusted && event.pointerId === pointer;

    listen("pointermove", (event) => {
      if (!isIt(event)) return;
      if ((event.buttons & 1) === 0) return end("cancel", false);
      point.current = event;
      now.current.aim();
    });
    listen("pointerup", (event) => {
      if (!isIt(event) || event.button !== 0) return;
      point.current = event;
      now.current.aim();
      end("letGo", false);
    });
    listen("pointercancel", (event) => {
      if (isIt(event)) end("cancel", false);
    });
    listen("lostpointercapture", (event) => {
      if (isIt(event)) end("cancel", true);
    });
    // The user has gone to another app. Something inside the page can lose the
    // keyboard too, and that is nothing.
    listen("blur", ({ target }) => {
      if (target === window) end("cancel", true);
    });
    listen("contextmenu", (event) => {
      event.preventDefault();
      event.stopImmediatePropagation();
    });
    listen("keydown", (event) => {
      const isEscape = event.key === "Escape";
      // What arranges the tabs waits until this is over. The rest is for whoever
      // has the keyboard.
      if (!isEscape && actionOf(event) === undefined && !isUndoKey(event))
        return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (isEscape) end("cancel", true);
    });
    try {
      // From now on it is heard of wherever it goes, also outside of the window.
      it?.setPointerCapture(pointer);
    } catch {
      end("cancel", false);
    }
    chip.current?.showPopover();
    return () => {
      if (it?.hasPointerCapture(pointer)) it.releasePointerCapture(pointer);
      if (!over.signal.aborted) ignoreClick(true);
      over.abort();
    };
  }, []);

  // Another window can have changed the tabs, or this one its size.
  const stack =
    "tab" in what ? stackWith(layout, what.tab) : stackOf(layout, what.stack);
  const isThere = stack !== undefined;
  // biome-ignore lint/correctness/useExhaustiveDependencies: what the places depend on.
  useLayoutEffect(() => {
    ground.current = undefined;
    if (isThere) now.current.aim();
    else now.current.cancel();
  }, [layout, room, isFilled, isThere]);

  const move = to && { what, to, ids };
  const found = move && planFor(layout, move, room);
  const plan = typeof found === "string" ? undefined : found;
  const words =
    to === undefined
      ? "Let go to put it back"
      : typeof found === "string"
        ? NO_PLAN[found]
        : capital(spotWords(layout, what, to, isolated(nameOf)));
  useEffect(() => {
    if (isThere) announce(`${words}.`);
  }, [words, isThere]);
  // It has another size with other words.
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above.
  useLayoutEffect(() => {
    if (chip.current) follow(chip.current, point.current);
  }, [words]);

  const sides = useMemo(
    () => sidesFor(layout, { what, ids }, room),
    [layout, what, ids, room],
  );
  const tab =
    "tab" in what
      ? stack?.tabs.find(({ id }) => id === what.tab)
      : frontOf(stack);
  const each = tab && draw(tab);
  return (
    <>
      <Preview {...view} move={move} plan={plan} />
      {/* Over everything in the area, so that nothing there is pointed at. */}
      <div className="drag-sheet" aria-hidden="true">
        {!isFilled &&
          sides.map((side) => (
            <div
              key={side}
              className="drag-side"
              data-side={side}
              data-on={
                (plan && to?.at === "outside" && to.side === side) || undefined
              }
            />
          ))}
      </div>
      <div ref={chip} popover="manual" className="drag-chip" aria-hidden="true">
        <div className="drag-thing">
          {each && (
            <span className="tab-icon">
              <KindIcon kind={each.tab.kind} />
              <StateMark mark={each.mark} works={each.facts.works} />
            </span>
          )}
          <bdi>{movedWords(layout, what, nameOf)}</bdi>
        </div>
        <div className="drag-place" data-lands={plan ? "" : undefined}>
          {words}
        </div>
      </div>
    </>
  );
}

/** Beside the pointer, and always inside of the window. */
function follow(chip: HTMLElement, { clientX, clientY }: OnPage): void {
  const AWAY = 14;
  const beside = (at: number, size: number, most: number) =>
    at + AWAY + size > most ? Math.max(0, at - AWAY - size) : at + AWAY;
  const x = beside(clientX, chip.offsetWidth, innerWidth);
  const y = beside(clientY, chip.offsetHeight, innerHeight);
  chip.style.translate = `${x}px ${y}px`;
}
