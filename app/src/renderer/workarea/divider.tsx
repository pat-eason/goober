// The line between two panes, which can be moved with the mouse and with the
// arrow keys. While it moves, only the picture changes. What is stored, and what
// the programs in the terminals hear of, comes once, at the end.

import {
  type KeyboardEvent,
  type PointerEvent,
  useEffect,
  useRef,
} from "react";
import { type Divider, LINE } from "./layout/panes.ts";
import { LAST_TURN } from "./panels.tsx";

const STEP = 0.02;
const LARGE_STEP = 0.1;
/** After the last key press that moved it. */
const RESTS_MS = 400;

export function DividerLine({
  divider,
  label,
  move,
  keep,
  cancel,
  equalise,
}: {
  divider: Divider;
  /** Which panes it is between. */
  label: string;
  /** Show it there. */
  move: (ratio: number) => void;
  /** It is where the user wants it. */
  keep: () => void;
  /** Go back to where it was. */
  cancel: () => void;
  equalise: () => void;
}) {
  const { direction, ratio, line, within } = divider;
  const isRow = direction === "row";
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

  const at = (event: PointerEvent) => (isRow ? event.clientX : event.clientY);
  const length = (isRow ? within.width : within.height) - LINE;

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const [less, more] = isRow
      ? ["ArrowLeft", "ArrowRight"]
      : ["ArrowUp", "ArrowDown"];
    const step = event.shiftKey ? LARGE_STEP : STEP;
    if (event.key === less || event.key === more) {
      move(ratio + (event.key === less ? -step : step));
      clearTimeout(timer.current);
      timer.current = setTimeout(() => settle(keep), RESTS_MS);
    } else if (event.key === "Enter") settle(equalise);
    else if (event.key === "Escape") {
      drag.current = undefined;
      settle(cancel);
    } else return;
    event.preventDefault();
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a rule cannot be moved.
    <div
      className="work-divider"
      role="separator"
      tabIndex={0}
      data-direction={direction}
      aria-orientation={isRow ? "vertical" : "horizontal"}
      aria-label={label}
      aria-valuenow={Math.round(ratio * 100)}
      aria-valuemin={5}
      aria-valuemax={95}
      title="Drag to resize. Double-click to make them equal."
      style={{
        ...LAST_TURN,
        marginInlineStart: line.x,
        marginBlockStart: line.y,
        width: line.width,
        height: line.height,
      }}
      onKeyDown={onKeyDown}
      onBlur={() => {
        if (timer.current !== undefined) settle(keep);
      }}
      onDoubleClick={equalise}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { start: at(event), from: ratio * length };
      }}
      onPointerMove={(event) => {
        const { current } = drag;
        if (current === undefined || length <= 0) return;
        move((current.from + at(event) - current.start) / length);
      }}
      onLostPointerCapture={() => {
        if (drag.current === undefined) return;
        drag.current = undefined;
        keep();
      }}
    />
  );
}
