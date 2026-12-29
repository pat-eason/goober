// The button that starts a coding tool, or sends something to one that is open. It
// counts once it has been in view and in its place for a moment, with what it is about
// on the page. So these do nothing: a click that was meant for what was there before,
// the second half of a double click, a key that is held, and a click before the engine
// has answered.
// The app's main process asks for a real click or key as well: see main/ipc.ts.

import {
  type ReactNode,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";
import { TO_PRESS_MS, useTimeToLook } from "../inbox/look.ts";
import { Button, type Weight } from "../settings/parts/parts.tsx";

export function StartButton({
  weight = "main",
  what,
  off,
  describedBy,
  press,
  tooEarly,
  children,
}: {
  weight?: Weight;
  /** What it would start. With another one the time begins anew. */
  what: string;
  /** There is nothing to start yet. It keeps the keyboard and does nothing. */
  off: boolean;
  describedBy: string;
  press: () => void;
  tooEarly: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const moves = useMoves(ref);
  const { isReady, check } = useTimeToLook(
    ref,
    `${moves} ${what}`,
    TO_PRESS_MS,
  );
  return (
    <Button
      ref={ref}
      weight={weight}
      busy={off}
      aria-describedby={describedBy}
      data-start=""
      data-ready={(isReady && !off) || undefined}
      onKeyDown={(event) => {
        // Return clicks for as long as it is held.
        if (event.repeat && event.key === "Enter") event.preventDefault();
      }}
      onClick={(event) => {
        // The second half of a double click was meant for what was here before.
        if (event.detail > 1) return;
        if (check()) press();
        else tooEarly();
      }}
    >
      {children}
    </Button>
  );
}

/**
 * How often it may have moved. It is at the end of the bar, and that is at the end
 * of the page, so it moves when one of them has another size. Without this it would
 * look ready in a new place, and the first press there would not count.
 */
function useMoves(ref: RefObject<HTMLElement | null>): number {
  const [moves, setMoves] = useState(0);
  useEffect(() => {
    const observer = new ResizeObserver(() => setMoves((so) => so + 1));
    for (const around of [".handoff-bar", ".plan"]) {
      const it = ref.current?.closest(around);
      if (it) observer.observe(it);
    }
    return () => observer.disconnect();
  }, [ref]);
  return moves;
}
