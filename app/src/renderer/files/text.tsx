// The rows of a file or a change. There can be very many, so only those on screen
// are in the page. All of it is text, whatever is in the file: no markup, no
// links, and characters that hide are written out.

import {
  type CSSProperties,
  memo,
  type ReactNode,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useSize } from "../drawer/rows.tsx";
import type { Span } from "../highlight/highlight.ts";
import { unhidden } from "../shell/hidden.ts";
import { changedWords, type Range } from "./data/changed-words.ts";
import { lineOf, type Row } from "./data/lines.ts";
import { nextChange, type Spot, spotAt, topOf } from "./data/spot.ts";
import { isPlain } from "./review.tsx";
import { leftOut } from "./words.ts";

/** Rows above and below what is seen, for whoever scrolls fast. */
const MORE = 10;

/** Where each was read, for as long as the window is there. */
const read = new Map<string, Spot>();

const SIGNS = { line: " ", added: "+", removed: "-" } as const;

const Line = memo(function Line({
  kind,
  number,
  text,
  spans,
  changed,
  isOpen,
  isWanted,
  hasSign,
}: {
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
      data-kind={kind}
      data-wanted={isWanted || undefined}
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
  /** The number of a line to go to. `onSeen` says that this is there. */
  wanted?: number | undefined;
  onSeen?: () => void;
  /** In place of rows. */
  children: ReactNode;
}) {
  const body = useRef<HTMLElement>(null);
  const size = useSize(body);
  const [top, setTop] = useState(0);
  const row = size?.row ?? 0;
  const isThere = row > 0 && rows.length > 0;
  const changed = useMemo(() => changedWords(rows), [rows]);

  const room = size?.room ?? 0;
  const now = useRef({ rows, row });
  now.current = { rows, row };
  // biome-ignore lint/correctness/useExhaustiveDependencies: with more lines around it, one is at the same place.
  useLayoutEffect(() => {
    if (!isThere || !body.current) return;
    const { rows, row } = now.current;
    const spot = read.get(place);
    body.current.scrollTop = spot ? topOf(rows, spot, row) : 0;
  }, [isThere, place, isAll]);
  // Whoever has not moved yet looks at something as well.
  useEffect(() => {
    if (!isThere || !body.current || read.has(place)) return;
    const { scrollTop: top } = body.current;
    const spot = spotAt(rows, { top, room, height: row });
    if (spot) read.set(place, spot);
  }, [isThere, place, rows, room, row]);
  // It stays marked for as long as the text is there, or until the next one.
  const [marked, setMarked] = useState<number>();
  useLayoutEffect(() => {
    if (!isThere || wanted === undefined || !body.current) return;
    const at = rows.findLastIndex(
      ({ kind, number }) => kind !== "part" && number <= wanted,
    );
    // With what is above it. Whoever reads a line wants to know where it is.
    body.current.scrollTop = Math.max(0, at * row - room / 3);
    setMarked(rows[at]?.number);
    onSeen?.();
  }, [isThere, wanted, rows, row, room, onSeen]);
  useEffect(() => {
    if (turned > 0) body.current?.focus({ preventScroll: true });
  }, [turned]);

  const go = (by: 1 | -1) => {
    const text = body.current;
    if (!isThere || !text) return;
    // Where the one is that somebody came to, a third from the top.
    const here = Math.round((text.scrollTop + room / 3) / row);
    const at = nextChange(rows, here, by);
    if (at !== undefined) text.scrollTop = Math.max(0, at * row - room / 3);
  };
  useLayoutEffect(() => {
    if (step) step.current = go;
  });

  const from = isThere ? Math.max(0, Math.floor(top / row) - MORE) : 0;
  const to = isThere ? Math.ceil((top + (size?.room ?? 0)) / row) + MORE : 0;
  const last = rows.at(-1)?.number ?? 0;
  return (
    <section
      ref={body}
      className="view-body"
      aria-label={label}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: the keyboard has to scroll it.
      tabIndex={0}
      onScroll={({ currentTarget: { scrollTop } }) => {
        setTop(scrollTop);
        const spot =
          isThere && spotAt(rows, { top: scrollTop, room, height: row });
        if (spot) read.set(place, spot);
      }}
      onKeyDown={(event) => {
        if (!isChange || !isPlain(event)) return;
        if (event.key !== "n" && event.key !== "p") return;
        event.preventDefault();
        go(event.key === "n" ? 1 : -1);
      }}
    >
      <div className="rows-probe" />
      {children}
      {isThere && (
        <div
          className="view-rows"
          style={
            {
              height: rows.length * row,
              "--view-digits": String(last).length,
              "--view-width": width,
            } as CSSProperties
          }
        >
          <div style={{ transform: `translateY(${from * row}px)` }}>
            {rows.slice(from, to).map((it, at) => (
              <Line
                // biome-ignore lint/suspicious/noArrayIndexKey: where it is, is what it is.
                key={from + at}
                kind={it.kind}
                number={it.number}
                text={it.text}
                spans={colors[from + at]}
                changed={changed(from + at)}
                isOpen={it.kind !== "part" && it.isOpen === true}
                isWanted={it.kind !== "part" && it.number === marked}
                hasSign={isChange}
              />
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
