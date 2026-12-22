// The edge of the drawer, which can be moved with the mouse and with the arrow
// keys. While it moves only the picture changes. What is stored, and what the
// programs in the terminals beside it hear of, comes once, at the end.

import { type KeyboardEvent, useEffect, useRef } from "react";
import { DRAWER } from "./words.ts";

const STEP = 20;
const LARGE_STEP = 80;
/** After the last key press that moved it. */
const RESTS_MS = 400;

export function Edge({
  width,
  least,
  most,
  move,
  keep,
  cancel,
  reset,
}: {
  /** Pixels, as the other two. */
  width: number;
  least: number;
  most: number;
  /** Show it as wide as this. */
  move: (width: number) => void;
  /** It is as the user wants it. */
  keep: () => void;
  /** Go back to how it was. */
  cancel: () => void;
  /** As wide as it is at first. */
  reset: () => void;
}) {
  const drag = useRef<{ start: number; from: number }>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const now = useRef(keep);
  now.current = keep;
  useEffect(
    () => () => {
      // It is gone, or the screen is.
      if (timer.current !== undefined) now.current();
      clearTimeout(timer.current);
    },
    [],
  );
  const settle = (then: () => void) => {
    clearTimeout(timer.current);
    timer.current = undefined;
    then();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const step = event.shiftKey ? LARGE_STEP : STEP;
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      move(width + (event.key === "ArrowLeft" ? step : -step));
      clearTimeout(timer.current);
      timer.current = setTimeout(() => settle(keep), RESTS_MS);
    } else if (event.key === "Enter") settle(reset);
    else if (event.key === "Escape" && (drag.current || timer.current)) {
      drag.current = undefined;
      settle(cancel);
      // Nothing else is closed by it.
      event.stopPropagation();
    } else return;
    event.preventDefault();
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a rule cannot be moved.
    <div
      className="drawer-edge"
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={DRAWER.width}
      aria-valuenow={width}
      aria-valuemin={least}
      aria-valuemax={most}
      title={DRAWER.size}
      onKeyDown={onKeyDown}
      onBlur={() => {
        if (timer.current !== undefined) settle(keep);
      }}
      onDoubleClick={reset}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { start: event.clientX, from: width };
      }}
      onPointerMove={(event) => {
        const { current } = drag;
        if (current !== undefined)
          move(current.from - event.clientX + current.start);
      }}
      onLostPointerCapture={() => {
        if (drag.current === undefined) return;
        drag.current = undefined;
        keep();
      }}
    />
  );
}
