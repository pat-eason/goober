// The rows of a file or a change. There can be very many, so only those on screen
// are in the page. All of it is text, whatever is in the file: no markup, no
// links, and characters that hide are written out.
//
// Between the rows there can be comments: see between.tsx. When one comes, goes or
// grows, what is on screen stays where it is.

import {
  type CSSProperties,
  type MouseEvent,
  memo,
  type PointerEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useSize } from "../drawer/rows.tsx";
import { FindHere } from "../find/here.tsx";
import type { Span } from "../highlight/highlight.ts";
import { announce } from "../settings/parts/messages.ts";
import { unhidden } from "../shell/hidden.ts";
import {
  Between,
  type Block,
  betweenWithFocus,
  usePlaces,
} from "./between.tsx";
import { changedWords, type Range } from "./data/changed-words.ts";
import { lineOf, type Row } from "./data/lines.ts";
import {
  type LineAt,
  lineAt,
  type Picked,
  pick,
  rowBeside,
  rowOf,
} from "./data/picked.ts";
import type { Places } from "./data/places.ts";
import {
  lineOfChange,
  nextChange,
  rowOnScreen,
  type Spot,
  spotAt,
  topOf,
} from "./data/spot.ts";
import { RowsFinder } from "./finder.ts";
import { isPlain } from "./review.tsx";
import { COMMENT_HINT, leftOut, wordsOfRow } from "./words.ts";

/** Rows above and below what is seen, for whoever scrolls fast. */
const MORE = 10;

/** Where each was read, for as long as the window is there. */
const read = new Map<string, Spot>();

const SIGNS = { line: " ", added: "+", removed: "-" } as const;

/** What somebody can say about lines. */
export interface Comments {
  /** From the top down. */
  blocks: readonly Block[];
  /** `text` is what they have written before there was a field for it. */
  write: (picked: Picked, text?: string) => void;
  /** The user is done with these, which are about one line. */
  done: (keys: readonly string[]) => void;
}

/** What the keys are for: one line, or all from one to another one. */
interface Cursor {
  from: LineAt;
  to: LineAt;
}

const Line = memo(function Line({
  row,
  kind,
  number,
  text,
  spans,
  changed,
  isOpen,
  isWanted,
  isPicked,
  isNoted,
  hasSign,
}: {
  /** Which one of all it is. */
  row: number;
  kind: Row["kind"];
  number: number;
  text: string;
  /** What has a colour in it. */
  spans: readonly Span[] | undefined;
  /** What is another text than before. */
  changed: readonly Range[];
  isOpen: boolean;
  /** Somebody came for this one. */
  isWanted: boolean;
  /** The keys are for this one. */
  isPicked: boolean;
  /** There is a comment about it. */
  isNoted: boolean;
  /** It is one of a change. */
  hasSign: boolean;
}) {
  if (kind === "part")
    return (
      <div className="view-line view-part">
        Line {number.toLocaleString("en")}
        <span className="view-around code">
          {unhidden(text.slice(0, 200), "\t")}
        </span>
      </div>
    );
  const [shown, left] = lineOf(text, spans, changed);
  return (
    <div
      className="view-line code"
      data-row={row}
      data-kind={kind}
      data-wanted={isWanted || undefined}
      data-picked={isPicked || undefined}
      data-noted={isNoted || undefined}
    >
      <span className="view-number" aria-hidden="true">
        {number}
      </span>
      {hasSign && <span className="view-sign">{SIGNS[kind]}</span>}
      <span className="view-text">
        {shown.map(({ text, kind, isChanged }, at) =>
          kind === undefined && !isChanged ? (
            text
          ) : (
            <span
              // biome-ignore lint/suspicious/noArrayIndexKey: a place in the line.
              key={at}
              className={kind && `code-${kind}`}
              data-changed={isChanged || undefined}
            >
              {text}
            </span>
          ),
        )}
      </span>
      {left > 0 && <span className="view-left">{leftOut(left)}</span>}
      {isOpen && <span className="view-left">no line break at the end</span>}
    </div>
  );
});

const NONE: readonly Block[] = [];

const isIn = (rows: readonly [number, number] | undefined, at: number) =>
  rows !== undefined && rows[0] <= at && at <= rows[1];

export function Text({
  rows,
  colors,
  width,
  isChange,
  isAll = false,
  step,
  label,
  place,
  turned,
  wanted,
  onSeen,
  comments,
  isComing = false,
  children,
}: {
  rows: readonly Row[];
  /** For each of them what has a colour in it. None when it has no colours. */
  colors: readonly (readonly Span[])[];
  /** Characters in the longest one. */
  width: number;
  isChange: boolean;
  /** Of a change, also the lines that are the same. */
  isAll?: boolean;
  /** Gets what leads to the change below or above. */
  step?: RefObject<((by: 1 | -1) => void) | undefined>;
  /** For a screen reader. */
  label: string;
  /** Tells it from every other file and view, to come back to where one was. */
  place: string;
  /** Each time this grows, the keyboard comes here. */
  turned: number;
  /** The line to go to. `onSeen` says that this is there. */
  wanted?: LineAt | undefined;
  onSeen?: () => void;
  comments?: Comments | undefined;
  /** The rows aren't there yet. */
  isComing?: boolean;
  /** In place of rows. */
  children: ReactNode;
}) {
  const body = useRef<HTMLElement>(null);
  const size = useSize(body);
  const [top, setTop] = useState(0);
  const { row, room } = size ?? { row: 0, room: 0 };
  const isThere = row > 0 && rows.length > 0;
  const changed = useMemo(() => changedWords(rows), [rows]);
  const blocks = comments?.blocks ?? NONE;
  const [places, heights, measured] = usePlaces(row, rows.length, blocks);

  // Whatever comes or goes above it, what somebody looks at stays where it is. For
  // whoever writes, that is what they write.
  const was = useRef<{ rows: readonly Row[]; places: Places }>(undefined);
  useLayoutEffect(() => {
    const before = was.current;
    was.current = { rows, places };
    const it = body.current;
    if (!isThere || !it || !before || before.places.row === 0) return;
    const key = betweenWithFocus(it);
    const [old, now] = [before.places, places].map((places) =>
      key === undefined ? undefined : places.topOfGap(key),
    );
    let by = 0;
    if (old !== undefined && now !== undefined) by = now - old;
    else if (before.rows === rows) {
      const at = before.places.firstBelow(it.scrollTop);
      by = places.topOf(at) - before.places.topOf(at);
    }
    if (by !== 0) it.scrollTop += by;
  }, [rows, places, isThere]);

  const now = useRef({ rows, places });
  now.current = { rows, places };
  // biome-ignore lint/correctness/useExhaustiveDependencies: with more lines around it, one is at the same place.
  useLayoutEffect(() => {
    if (!isThere || !body.current) return;
    const { rows, places } = now.current;
    const spot = read.get(place);
    body.current.scrollTop = spot ? topOf(rows, spot, places) : 0;
  }, [isThere, place, isAll]);
  // Whoever has not moved yet looks at something as well.
  useEffect(() => {
    if (!isThere || !body.current || read.has(place)) return;
    const { scrollTop: top } = body.current;
    const spot = spotAt(rows, places, { top, room });
    if (spot) read.set(place, spot);
  }, [isThere, place, rows, room, places]);

  /** With what is above it. Whoever goes to a line wants to know where it is. */
  const goTo = useCallback(
    (at: number) => {
      const it = body.current;
      if (it)
        it.scrollTop = Math.max(0, now.current.places.topOf(at) - room / 3);
    },
    [room],
  );
  const [finder] = useState(() => new RowsFinder());
  useLayoutEffect(() => {
    const it = body.current;
    if (!it) return;
    const first = () => now.current.places.firstBelow(it.scrollTop);
    finder.draw({ body: it, rows, goTo, first });
  });
  // It stays marked for as long as the text is there, or until the next one.
  const [marked, setMarked] = useState<number>();
  const [cursor, setCursor] = useState<Cursor>();
  const setLine = useCallback((row: Row | undefined) => {
    const line = lineAt(row);
    setCursor(line && { from: line, to: line });
  }, []);
  useLayoutEffect(() => {
    if (!isThere || wanted === undefined) return;
    const at =
      rowOf(rows, wanted) ??
      rows.findLastIndex(
        (row) => row.kind !== "part" && row.number <= wanted.number,
      );
    goTo(at);
    if (!isChange) setMarked(rows[at]?.number);
    setLine(rows[at]);
    onSeen?.();
  }, [isThere, wanted, rows, isChange, goTo, setLine, onSeen]);
  useEffect(() => {
    if (turned > 0) body.current?.focus({ preventScroll: true });
  }, [turned]);

  // The field that somebody has just opened is seen, with the line above it.
  const open = blocks.find(({ isOpen }) => isOpen)?.key;
  const isMeasured = open !== undefined && (heights.get(open) ?? 0) > 0;
  const openHeight = useRef(0);
  openHeight.current = (open !== undefined && heights.get(open)) || 0;
  useLayoutEffect(() => {
    const it = body.current;
    if (!isThere || open === undefined || !isMeasured || !it) return;
    const { places } = now.current;
    const top = places.topOfGap(open) ?? 0;
    const least = top + openHeight.current - it.clientHeight;
    const most = Math.max(0, top - places.row);
    it.scrollTop = Math.min(most, Math.max(it.scrollTop, least));
  }, [open, isMeasured, isThere]);

  // The keys ------------------------------------------------------------------------

  const first = useMemo(
    () => cursor && rowOf(rows, cursor.from),
    [rows, cursor],
  );
  const last = useMemo(() => cursor && rowOf(rows, cursor.to), [rows, cursor]);
  const picked =
    first === undefined || last === undefined
      ? undefined
      : pick(rows, first, last);
  /** Whoever has scrolled away from there has left it. */
  const cursorAt = (): number | undefined => {
    if (last === undefined || !body.current) return undefined;
    const { scrollTop } = body.current;
    const top = places.topOf(last);
    return top >= scrollTop && top + row <= scrollTop + room ? last : undefined;
  };
  /** How many rows from this one on are on screen, when it is this far down. */
  const below = (down: number) => Math.floor((room - down) / row) - 1;
  const onScreen = () => {
    const top = body.current?.scrollTop ?? 0;
    const at = rowOnScreen(rows, places, { top, room });
    if (at === undefined) return undefined;
    return lineOfChange(rows, at, below(places.topOf(at) - top));
  };

  const go = (by: 1 | -1) => {
    if (!isThere || !body.current) return;
    // Where the one is that somebody came to, a third from the top. Who has just
    // begun hasn't come to one yet, also when all of it is on the screen.
    const { scrollTop } = body.current;
    const isNew = by > 0 && scrollTop === 0 && cursor === undefined;
    const third = isNew ? -1 : places.at(scrollTop + room / 3 + row / 2);
    const at = nextChange(rows, cursorAt() ?? third, by);
    if (at === undefined) return;
    goTo(at);
    setLine(rows[lineOfChange(rows, at, below(room / 3))]);
  };
  useLayoutEffect(() => {
    if (step) step.current = go;
  });

  /** To the line above or below, or to have that one as well. */
  const move = (by: 1 | -1, isMore: boolean) => {
    const it = body.current;
    const from = cursorAt();
    const at =
      from === undefined
        ? onScreen()
        : rowBeside(rows, from, by, isMore ? cursor?.from.side : undefined);
    const line = at === undefined ? undefined : lineAt(rows[at]);
    if (!it || at === undefined || line === undefined) return;
    if (isMore && cursor && first !== undefined && from !== undefined) {
      // Not over what is left out, and not more than one comment can be about.
      if (!pick(rows, first, at)?.rows.includes(at)) return;
      setCursor({ from: cursor.from, to: line });
    } else setLine(rows[at]);
    const top = places.topOf(at);
    const least = top + row - it.clientHeight;
    it.scrollTop = Math.min(top, Math.max(it.scrollTop, least));
    announce(wordsOfRow(rows[at]));
  };

  /** What a field was opened for that doesn't have the keyboard yet. */
  const written = useRef<Picked>(undefined);
  const write = (text?: string) => {
    const at = cursorAt();
    const other = at === undefined ? onScreen() : undefined;
    const lines = other === undefined ? picked : pick(rows, other);
    if (lines === undefined) return;
    if (other !== undefined) setLine(rows[other]);
    written.current = lines;
    comments?.write(lines, text);
  };

  const keys: Record<string, false | ((isMore: boolean) => void)> = {
    n: isChange && (() => go(1)),
    p: isChange && (() => go(-1)),
    ...(comments && {
      c: () => write(),
      d() {
        const at = cursorAt();
        if (at === undefined) return;
        // Below a line that has changed, too: it isn't what they are about now.
        const here = blocks.filter(
          ({ about, after }) => after === at || isIn(about, at),
        );
        comments.done(here.map(({ key }) => key));
      },
      ArrowDown: (isMore) => move(1, isMore),
      ArrowUp: (isMore) => move(-1, isMore),
    }),
  };

  // Whoever goes from file to file is faster than the next one is read. So what they
  // press before it is there counts then, one after the other. After a C it is what
  // they write.
  const early = useRef<{ key: string; isMore: boolean }[]>([]);
  const [turn, setTurn] = useState(0);
  const isSoon = !isThere && (isComing || rows.length > 0);
  // Nor is it before it has gone to the line that they want to see.
  const isEarly = isSoon || (isThere && wanted !== undefined);
  // biome-ignore lint/correctness/useExhaustiveDependencies: each key is for what the one before it has led to.
  useEffect(() => {
    if (isEarly) return;
    const first = early.current.shift();
    if (first === undefined) return;
    const does = isThere && keys[first.key];
    if (!isThere || first.key === "c") {
      const rest = early.current.splice(0);
      if (isThere) write(rest.map(({ key }) => key).join(""));
    } else if (does) does(first.isMore);
    if (early.current.length > 0) setTurn((turn) => turn + 1);
  }, [turn, isThere, isEarly]);
  // Between a C and the field that then has the keys, there can be time for a letter.
  useEffect(() => {
    if (open === undefined) written.current = undefined;
  }, [open]);
  const press = (event: ReactKeyboardEvent) => {
    // What is typed into a comment is no key for the text.
    if (event.target !== event.currentTarget || !isPlain(event)) return;
    const { key, shiftKey: isMore } = event;
    const isLetter = key.length === 1;
    const isWritten = isLetter && early.current.some(({ key }) => key === "c");
    if (isLetter && written.current) {
      comments?.write(written.current, key);
    } else {
      const does = (isThere || isSoon) && keys[key];
      if (!isWritten && !does) return;
      if (isWritten || isEarly || early.current.length > 0) {
        early.current.push({ key, isMore });
        setTurn((turn) => turn + 1);
      } else if (does) does(isMore);
    }
    event.preventDefault();
    // What is written is no key for anything else either.
    if (isWritten || written.current) event.stopPropagation();
  };

  // The mouse, on the numbers of the lines ----------------------------------------

  const [drag, setDrag] = useState<{ from: number; to: number }>();
  const rowAt = ({ currentTarget, clientY }: MouseEvent<HTMLElement>) => {
    const { top } = currentTarget.getBoundingClientRect();
    return Math.min(places.at(clientY - top), rows.length - 1);
  };
  const isOnNumber = ({ target }: PointerEvent<HTMLElement>) =>
    target instanceof Element && target.closest(".view-number") !== null;
  const mouse = comments && {
    onPointerDown(event: PointerEvent<HTMLElement>) {
      if (event.button !== 0 || !isOnNumber(event)) return;
      const at = rowAt(event);
      const isMore = event.shiftKey && first !== undefined;
      event.currentTarget.setPointerCapture(event.pointerId);
      setDrag({ from: isMore ? first : at, to: at });
    },
    onPointerMove(event: PointerEvent<HTMLElement>) {
      if (drag === undefined) return;
      const to = rowAt(event);
      if (to !== drag.to) setDrag({ ...drag, to });
    },
    onPointerUp() {
      if (drag === undefined) return;
      setDrag(undefined);
      const lines = pick(rows, drag.from, drag.to);
      if (lines === undefined) return;
      const [from, to] = lines.rows.map((at) => lineAt(rows[at]));
      if (from && to) setCursor({ from, to });
      comments.write(lines);
    },
    onPointerCancel: () => setDrag(undefined),
  };
  const onClick = (event: MouseEvent<HTMLElement>) => {
    // On its text. Whoever marks some of that wants to copy it.
    const { target } = event;
    if (!(target instanceof Element) || !target.closest(".view-line")) return;
    if (target.closest(".view-number") || !getSelection()?.isCollapsed) return;
    setLine(rows[rowAt(event)]);
  };

  // What is drawn -------------------------------------------------------------------

  const from = isThere ? Math.max(0, places.at(top) - MORE) : 0;
  const to = Math.min(rows.length, places.at(top + room) + 1 + MORE);
  const chosen = (drag ? pick(rows, drag.from, drag.to) : picked)?.rows;
  const lines: ReactNode[] = [];
  if (isThere)
    for (let at = from; at < to; at++) {
      const it = rows[at];
      if (it === undefined) break;
      const isLine = it.kind !== "part";
      lines.push(
        <Line
          key={at}
          row={at}
          kind={it.kind}
          number={it.number}
          text={it.text}
          spans={colors[at]}
          changed={changed(at)}
          isOpen={isLine && it.isOpen === true}
          isWanted={isLine && it.number === marked}
          isPicked={isLine && isIn(chosen, at)}
          isNoted={isLine && blocks.some(({ about }) => isIn(about, at))}
          hasSign={isChange}
        />,
      );
      for (const { key, height } of places.gapsIn(at, at + 1))
        lines.push(<div key={key} style={{ height }} />);
    }
  const between = blocks.map(({ key, node }) => (
    <Between
      key={key}
      name={key}
      top={isThere ? places.topOfGap(key) : undefined}
      measured={measured}
    >
      {node}
    </Between>
  ));
  return (
    <>
      <FindHere finder={finder} />
      <section
        ref={body}
        className="view-body"
        aria-label={label}
        aria-description={comments && isThere ? COMMENT_HINT : undefined}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: the keyboard has to scroll it.
        tabIndex={0}
        onScroll={({ currentTarget: { scrollTop } }) => {
          setTop(scrollTop);
          const spot =
            isThere && spotAt(rows, places, { top: scrollTop, room });
          if (spot) read.set(place, spot);
        }}
        onKeyDown={press}
        onBlur={({ target, currentTarget }) => {
          if (target === currentTarget) written.current = undefined;
        }}
      >
        <div className="rows-probe" />
        {children}
        {/* The same place in the page in both cases, so a field in it stays. */}
        {/* biome-ignore lint/a11y/noStaticElementInteractions: C does the same. */}
        {/* biome-ignore lint/a11y/useKeyWithClickEvents: the arrows do the same. */}
        <div
          className={isThere ? "view-rows" : "view-no-rows"}
          data-soon={isSoon || undefined}
          data-writes={comments !== undefined || undefined}
          style={
            isThere
              ? ({
                  height: places.height,
                  "--view-row": `${row}px`,
                  "--view-digits": String(rows.at(-1)?.number ?? 0).length,
                  "--view-width": width,
                } as CSSProperties)
              : undefined
          }
          {...mouse}
          onClick={comments && onClick}
        >
          <div style={{ transform: `translateY(${places.topOf(from)}px)` }}>
            {lines}
          </div>
          {between}
        </div>
      </section>
    </>
  );
}
