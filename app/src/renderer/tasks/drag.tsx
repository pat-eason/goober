// Moving a task with the mouse. Only a line shows where it would go, and nothing
// has moved until it is let go. Escape leaves everything as it was. The menu and
// the keys do the same without a mouse.

import { type PointerEvent, useEffect, useRef, useState } from "react";
import { Icon } from "../shell/icons.tsx";
import { TASK } from "./words.ts";

/** So near to the edge of the page, it scrolls. */
const NEAR = 48;
const FASTEST = 14;

/** Which one is held, and before how many of the others it would stand. */
export interface Held {
  id: string;
  to: number;
}

interface Drag extends Held {
  list: HTMLElement;
  y: number;
}

const rowsIn = (list: HTMLElement, without: string): HTMLElement[] =>
  [...list.querySelectorAll<HTMLElement>(":scope > [data-task]")].filter(
    ({ dataset }) => dataset.task !== without,
  );

function placeAt({ list, id, y }: Drag): number {
  const middles = rowsIn(list, id).map((row) => {
    const { top, height } = row.getBoundingClientRect();
    return top + height / 2;
  });
  return middles.filter((middle) => middle < y).length;
}

export function useDrag(drop: (held: Held) => void) {
  const [held, setHeld] = useState<Held>();
  const drag = useRef<Drag>(undefined);
  const dropped = useRef(drop);
  dropped.current = drop;
  const isHeld = held !== undefined;

  useEffect(() => {
    if (!isHeld) return;
    // The page goes on scrolling while the mouse rests at its edge.
    let frame = 0;
    const look = () => {
      frame = requestAnimationFrame(look);
      const now = drag.current;
      const page = now?.list.closest(".plan");
      if (!now || !page) return;
      const { top, bottom } = page.getBoundingClientRect();
      const over = Math.max(now.y - (bottom - NEAR), 0);
      const under = Math.max(top + NEAR - now.y, 0);
      page.scrollTop += Math.min((over - under) / 4, FASTEST);
      const to = placeAt(now);
      if (to !== now.to) {
        now.to = to;
        setHeld({ id: now.id, to });
      }
    };
    frame = requestAnimationFrame(look);
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      drag.current = undefined;
      setHeld(undefined);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [isHeld]);

  const grip = (id: string) => ({
    onPointerDown(event: PointerEvent<HTMLElement>) {
      const list = event.currentTarget.closest<HTMLElement>(".tasks");
      if (event.button !== 0 || list === null) return;
      // It is no text to select.
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
      const now: Drag = { id, list, y: event.clientY, to: 0 };
      now.to = placeAt(now);
      drag.current = now;
      setHeld({ id, to: now.to });
    },
    onPointerMove({ clientY }: PointerEvent) {
      if (drag.current) drag.current.y = clientY;
    },
    onPointerUp({ clientY }: PointerEvent) {
      const now = drag.current;
      if (now === undefined) return;
      now.y = clientY;
      drag.current = undefined;
      setHeld(undefined);
      dropped.current({ id, to: placeAt(now) });
    },
    onLostPointerCapture() {
      drag.current = undefined;
      setHeld(undefined);
    },
  });
  return { held, grip };
}

export type GripProps = ReturnType<ReturnType<typeof useDrag>["grip"]>;

/** Only for the mouse, so a screen reader has nothing of it. */
export const Grip = (props: GripProps) => (
  <span className="task-grip" aria-hidden="true" title={TASK.drag} {...props}>
    <Icon>
      <path
        strokeWidth={2}
        d="M6 4h.010M10 4h.010M6 8h.010M10 8h.010M6 12h.010M10 12h.010"
      />
    </Icon>
  </span>
);
