// What is between the rows of a text, such as comments. Each is as high as it wants
// to be, and says how high that is. All of them are in the page, so one that is
// being written stays what it is while somebody scrolls.

import {
  type ReactNode,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { type Placed, Places } from "./data/places.ts";

export interface Block extends Placed {
  key: string;
  /** Somebody writes in it, so it has to be seen. */
  isOpen: boolean;
  node: ReactNode;
}

type Measured = (key: string, height: number) => void;

/** Where everything is, with `blocks` from the top down. */
export function usePlaces(
  row: number,
  count: number,
  blocks: readonly Block[],
): [places: Places, heights: ReadonlyMap<string, number>, measured: Measured] {
  const [heights, setHeights] = useState<ReadonlyMap<string, number>>(
    () => new Map(),
  );
  const measured: Measured = useCallback((key, height) => {
    setHeights((now) =>
      now.get(key) === height ? now : new Map(now).set(key, height),
    );
  }, []);
  const gaps = blocks.map(({ key, after }) => ({
    key,
    after,
    height: heights.get(key) ?? 0,
  }));
  const said = JSON.stringify(gaps);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `said` is all of `gaps`.
  const places = useMemo(
    () => new Places(row, count, gaps),
    [row, count, said],
  );
  return [places, heights, measured];
}

/** Says how high it is, now and whenever that changes. */
export function Between({
  name,
  top,
  measured,
  children,
}: {
  name: string;
  /** Undefined where there are no rows. Then they are one below the other. */
  top: number | undefined;
  measured: Measured;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const it = ref.current;
    if (it === null) return;
    const read = () => measured(name, it.offsetHeight);
    read();
    const sizes = new ResizeObserver(read);
    sizes.observe(it);
    return () => sizes.disconnect();
  }, [name, measured]);
  return (
    <div
      ref={ref}
      className="view-between"
      data-between={name}
      style={top === undefined ? undefined : { top }}
    >
      <div className="view-stays">{children}</div>
    </div>
  );
}

/** The one of these that has the keyboard in it. */
export const betweenWithFocus = (text: HTMLElement): string | undefined => {
  const focused = document.activeElement;
  return text.contains(focused)
    ? focused?.closest<HTMLElement>("[data-between]")?.dataset.between
    : undefined;
};
