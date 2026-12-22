// What a tab is called in full, for one whose name has no room. It comes when the
// pointer rests on the tab or the keyboard is on it, and it is only text: there
// is nothing in it to press.

import {
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

const RESTS_MS = 500;
/** Time to go from the tab to the tooltip, which stays while it is pointed at. */
const LEAVES_MS = 150;
const EDGE = 8;

/** Where the pointer is, in pixels of the window. */
type Point = Pick<PointerEvent, "clientX" | "clientY">;

interface Open {
  /** The id of the tab. */
  id: string;
  element: Element;
}

export interface Tips {
  open: Open | undefined;
  /** The pointer is over another tab than before. */
  enter: (id: string, at: Point) => void;
  /** The pointer moves over a tab that has something to add. */
  over: (id: string, element: Element) => void;
  /** The pointer has left. */
  out: () => void;
  /** The keyboard has come to it. */
  focus: (id: string, element: Element) => void;
  /** The keyboard has left, and the pointer may still be there. */
  blur: (isPointed: boolean) => void;
  /**
   * It was clicked, or a key was pressed on it. Nothing opens until the pointer
   * has gone away and come back.
   */
  used: (id: string) => void;
  /** The pointer is on the tooltip itself. */
  stay: () => void;
}

export function useTips(): Tips {
  const [open, setOpen] = useState<Open>();
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const next = useRef<string>(undefined);
  const quiet = useRef<string>(undefined);
  const pointer = useRef<Point>(undefined);

  const later = useCallback((ms: number, then: () => void) => {
    clearTimeout(timer.current);
    timer.current = setTimeout(then, ms);
  }, []);
  const shut = useCallback(() => {
    clearTimeout(timer.current);
    next.current = undefined;
    setOpen(undefined);
  }, []);
  useEffect(() => {
    const onMove = ({ clientX, clientY }: PointerEvent) => {
      pointer.current = { clientX, clientY };
    };
    window.addEventListener("pointermove", onMove, { capture: true });
    return () => {
      clearTimeout(timer.current);
      window.removeEventListener("pointermove", onMove, { capture: true });
    };
  }, []);

  // Any key closes it, and does what it does all the same. It can be one for the
  // program in a terminal.
  useEffect(() => {
    if (open === undefined) return;
    const onKey = () => {
      quiet.current = open.id;
      shut();
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () =>
      window.removeEventListener("keydown", onKey, { capture: true });
  }, [open, shut]);

  return useMemo(
    () => ({
      open,
      // Either the pointer came to the tab, and the browser says so before it says
      // that the pointer has moved. Or it rests, and the tab came to the pointer:
      // whoever has just opened or moved that one knows what it is.
      enter(id, { clientX, clientY }) {
        const last = pointer.current;
        const isThere = last?.clientX === clientX && last.clientY === clientY;
        quiet.current = isThere ? id : undefined;
      },
      over(id, element) {
        if (quiet.current === id || next.current === id) return;
        next.current = id;
        later(RESTS_MS, () => setOpen({ id, element }));
      },
      out() {
        quiet.current = undefined;
        next.current = undefined;
        later(LEAVES_MS, () => setOpen(undefined));
      },
      focus(id, element) {
        if (quiet.current === id) return;
        next.current = id;
        later(0, () => setOpen({ id, element }));
      },
      blur(isPointed) {
        if (!isPointed) quiet.current = undefined;
        next.current = undefined;
        later(0, () => setOpen(undefined));
      },
      used(id) {
        shut();
        quiet.current = id;
      },
      stay: () => clearTimeout(timer.current),
    }),
    [open, later, shut],
  );
}

/** Words that lie on top of the page, below `at`. */
export function Tip({
  at,
  id,
  stay,
  out,
  children,
}: {
  at: Element;
  id: string;
  stay?: () => void;
  out?: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const it = ref.current;
    if (it === null) return;
    if (!it.matches(":popover-open")) it.showPopover();
    const from = at.getBoundingClientRect();
    const { width, height } = it.getBoundingClientRect();
    const x = Math.min(from.x, window.innerWidth - width - EDGE);
    const below = from.bottom + 4;
    const isTooLow = below + height > window.innerHeight - EDGE;
    it.style.insetInlineStart = `${Math.max(EDGE, x)}px`;
    it.style.insetBlockStart = `${isTooLow ? from.y - height - 4 : below}px`;
  });
  return (
    <div
      ref={ref}
      id={id}
      popover="manual"
      role="tooltip"
      className="work-tip"
      onPointerEnter={stay}
      onPointerLeave={out}
    >
      {children}
    </div>
  );
}
