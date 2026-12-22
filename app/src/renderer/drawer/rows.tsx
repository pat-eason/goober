// Rows of the same height, of which only those on screen are in the page. There
// can be thousands of them. The list is one stop for the keyboard, and the arrows
// lead from one row to the next.

import {
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

/** Rows above and below what is seen, for whoever scrolls fast. */
const MORE = 8;

interface Size {
  row: number;
  room: number;
}

/**
 * How high a row is, with the size of the text, and how high the list is. There
 * is a `rows-probe` in it that is as high as a row.
 */
export function useSize(list: RefObject<HTMLElement | null>): Size | undefined {
  const [size, setSize] = useState<Size>();
  useLayoutEffect(() => {
    const it = list.current;
    const probe = it?.querySelector<HTMLElement>(".rows-probe");
    if (!it || !probe) return;
    const read = () => {
      const [row, room] = [probe.offsetHeight, it.clientHeight];
      setSize((now) =>
        now?.row === row && now.room === room ? now : { row, room },
      );
    };
    read();
    const sizes = new ResizeObserver(read);
    sizes.observe(it);
    sizes.observe(probe);
    return () => sizes.disconnect();
  }, [list]);
  return size;
}

export interface RowProps {
  id: string;
  "aria-posinset": number;
  "aria-setsize": number;
}

/**
 * What is in a row: what is seen of it, and the same as one sentence for a screen
 * reader. Whatever is undefined or false isn't said.
 */
export const InRow = ({
  said,
  children,
}: {
  said: (string | false | null | undefined)[];
  children: ReactNode;
}) => (
  <>
    <span className="unseen">{said.filter(Boolean).join(", ")}</span>
    <span className="for-eyes" aria-hidden="true">
      {children}
    </span>
  </>
);

export function Rows<T>({
  items,
  keyOf,
  current,
  setCurrent,
  onKey,
  draw,
  role,
  label,
}: {
  items: readonly T[];
  keyOf: (item: T) => string;
  /** The key of the row that the keys are about. */
  current: string | undefined;
  setCurrent: (key: string) => void;
  /**
   * Whatever the arrows up and down don't do. True when it was one of those, or
   * the key of the row that it leads to.
   */
  onKey: (item: T, event: KeyboardEvent) => boolean | string;
  /** Everything of a row. What is given goes to the element with its role. */
  draw: (item: T, isCurrent: boolean, props: RowProps) => ReactNode;
  role: "listbox" | "tree";
  label: string;
}) {
  const list = useRef<HTMLDivElement>(null);
  const uid = useId();
  const size = useSize(list);
  const [top, setTop] = useState(0);
  const places = useMemo(
    () => new Map(items.map((item, at) => [keyOf(item), at])),
    [items, keyOf],
  );
  // When the row with the keys is gone, they go on with the one in its place.
  const last = useRef(0);
  const at =
    (current === undefined ? undefined : places.get(current)) ??
    Math.max(0, Math.min(last.current, items.length - 1));
  useLayoutEffect(() => {
    last.current = at;
  }, [at]);
  const row = size?.row ?? 0;

  // What is read stays where it is when something comes in above it.
  const first = useRef<{ key: string; at: number }>(undefined);
  useLayoutEffect(() => {
    const it = list.current;
    const now = first.current && places.get(first.current.key);
    if (it && first.current && now !== undefined && now !== first.current.at)
      it.scrollTop += (now - first.current.at) * row;
  }, [places, row]);
  useLayoutEffect(() => {
    const seen = row > 0 ? Math.floor(top / row) : 0;
    const item = items[seen];
    // At the top something new is seen as soon as it comes.
    first.current =
      item && top > 0 ? { key: keyOf(item), at: seen } : undefined;
  }, [items, keyOf, top, row]);

  const show = useCallback(
    (at: number) => {
      const it = list.current;
      if (it === null) return;
      if (at * row < it.scrollTop) it.scrollTop = at * row;
      const end = (at + 1) * row - it.clientHeight;
      if (end > it.scrollTop) it.scrollTop = end;
    },
    [row],
  );

  // The list begins where the user has left it, once that row is there. It never
  // goes there later, when somebody is reading something else.
  const isPlaced = useRef(false);
  const isThere = current !== undefined && places.has(current);
  useLayoutEffect(() => {
    if (isPlaced.current || row === 0 || !isThere) return;
    isPlaced.current = true;
    show(at);
  }, [row, isThere, at, show]);

  const onKeyDown = (event: KeyboardEvent) => {
    isPlaced.current = true;
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const item = items[at];
    if (item === undefined) return;
    const page = Math.max(1, Math.floor((size?.room ?? 0) / (row || 1)) - 1);
    const ways: Record<string, number | undefined> = {
      ArrowUp: at - 1,
      ArrowDown: at + 1,
      PageUp: at - page,
      PageDown: at + page,
      Home: 0,
      End: items.length - 1,
    };
    const way = ways[event.key];
    if (way !== undefined) {
      const to = Math.max(0, Math.min(items.length - 1, way));
      const next = items[to];
      if (next !== undefined) setCurrent(keyOf(next));
      show(to);
    } else {
      const done = onKey(item, event);
      if (done === false) return;
      if (done !== true) {
        setCurrent(done);
        show(places.get(done) ?? at);
      }
    }
    event.preventDefault();
  };

  const seen: number[] = [];
  if (row > 0 && size) {
    const from = Math.max(0, Math.floor(top / row) - MORE);
    const to = Math.min(
      items.length,
      Math.ceil((top + size.room) / row) + MORE,
    );
    for (let each = from; each < to; each++) seen.push(each);
    // The one that the keys are about is there for whoever listens to it.
    if (items.length > 0 && (at < from || at >= to)) seen.push(at);
  }

  const idOf = (at: number) => `${uid}${at}`;
  return (
    // biome-ignore lint/a11y/useAriaPropsSupportedByRole: both roles have it.
    // biome-ignore lint/a11y/noStaticElementInteractions: it has one of two roles.
    <div
      ref={list}
      className="rows-list"
      role={role}
      aria-label={label}
      aria-activedescendant={items.length > 0 ? idOf(at) : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onScroll={({ currentTarget }) => {
        isPlaced.current = true;
        setTop(currentTarget.scrollTop);
      }}
      onFocus={({ currentTarget }) => {
        // Not for a click, which would hit another row then.
        if (currentTarget.matches(":focus-visible")) show(at);
      }}
    >
      <div className="rows-probe" role="presentation" />
      <div
        className="rows-all"
        role="presentation"
        style={{ height: items.length * row }}
      >
        {seen.map((each) => {
          const item = items[each];
          return (
            item !== undefined && (
              <div
                key={keyOf(item)}
                className="rows-place"
                role="presentation"
                style={{
                  height: row,
                  transform: `translateY(${each * row}px)`,
                }}
              >
                {draw(item, each === at, {
                  id: idOf(each),
                  "aria-posinset": each + 1,
                  "aria-setsize": items.length,
                })}
              </div>
            )
          );
        })}
      </div>
    </div>
  );
}
