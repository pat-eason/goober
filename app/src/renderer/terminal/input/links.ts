// Links in what a program printed. Nothing here opens one: it finds them, and
// says what may be opened. The user sees the whole address first, whatever the
// text in the terminal says (see settings/parts/open-links.tsx).

import type { IBufferLine, IBufferRange, Terminal } from "@xterm/xterm";
import { externalAddress, localAddress } from "../../../preload/address.ts";
import { HIDDEN_CLASS } from "../../shell/hidden.ts";

export interface Link {
  /** The whole address, with a host in other scripts spelled out. */
  address: string;
  host: string;
  /** What main/ipc.ts lets through for a link from a terminal. */
  opens: boolean;
}

/** As in preload/address.ts. */
const MAX_ADDRESS = 2_048;

/** Undefined for everything that leads to no website. */
export function readLink(address: string): Link | undefined {
  if (address.length > MAX_ADDRESS || !URL.canParse(address)) return undefined;
  const { protocol, href, host } = new URL(address);
  if (protocol !== "https:" && protocol !== "http:") return undefined;
  return {
    address: href,
    host,
    opens: (externalAddress(href) ?? localAddress(href)) !== undefined,
  };
}

/** A character that nobody sees ends an address, as a space does. */
const ADDRESS = new RegExp(
  `\\bhttps?://[^\\s<>"'\`\\p{Cc}${HIDDEN_CLASS}]+`,
  "gu",
);

/** Where the addresses in a text are. */
export function findAddresses(
  text: string,
): { address: string; at: number; link: Link }[] {
  return [...text.matchAll(ADDRESS)].flatMap((match) => {
    const address = withoutEnd(match[0]);
    const link = readLink(address);
    return link ? [{ address, at: match.index, link }] : [];
  });
}

/** Without the punctuation of the sentence around it. */
function withoutEnd(address: string): string {
  let end = address;
  for (;;) {
    const last = end.at(-1) ?? "";
    const opened = { ")": "(", "]": "[", "}": "{" }[last];
    const isOver =
      opened === undefined
        ? /[.,;:!?|*\\]/.test(last)
        : end.split(opened).length < end.split(last).length;
    if (!isOver) return end;
    end = end.slice(0, -1);
  }
}

/** A line that goes on for longer is no address any more. */
const MOST_ROWS = 64;

interface Found {
  link: Link;
  range: IBufferRange;
}

interface Printed {
  text: string;
  /** How many it takes on the screen. */
  rows: number;
  /** Where on the screen `length` characters of it are, from `at` on. */
  rangeOf(at: number, length: number): IBufferRange | undefined;
}

/** The line that row `y` is a part of. Rows count from 0. */
export function lineAt(term: Terminal, y: number): Printed {
  const { active } = term.buffer;
  let first = y;
  while (first > 0 && y - first < MOST_ROWS && active.getLine(first)?.isWrapped)
    first -= 1;
  return lineFrom(term, first, 2 * MOST_ROWS);
}

/** The line that begins at row `first`, or what is in so many rows of it. */
export function lineFrom(
  { buffer, cols }: Terminal,
  first: number,
  most: number,
): Printed {
  const { active } = buffer;
  let text = "";
  /** The cell of each character of the text. */
  const places: [x: number, y: number][] = [];
  let row = first;
  for (; row - first < most; row++) {
    const line = active.getLine(row);
    if (!line || (row > first && !line.isWrapped)) break;
    for (const [x, characters] of cellsOf(line, cols)) {
      for (let i = 0; i < characters.length; i++) places.push([x, row]);
      text += characters;
    }
  }
  return {
    text,
    rows: row - first,
    rangeOf(at, length) {
      const start = places[at];
      const end = places[at + length - 1];
      // xterm.js counts both from 1.
      return (
        start &&
        end && {
          start: { x: start[0] + 1, y: start[1] + 1 },
          end: { x: end[0] + 1, y: end[1] + 1 },
        }
      );
    },
  };
}

/** The addresses in the line that row `y` is a part of. */
export function linksAt(term: Terminal, y: number): Found[] {
  const { text, rangeOf } = lineAt(term, y);
  return findAddresses(text).flatMap(({ address, at, link }) => {
    const range = rangeOf(at, address.length);
    return range ? [{ link, range }] : [];
  });
}

function* cellsOf(
  line: IBufferLine,
  cols: number,
): Generator<[number, string]> {
  for (let x = 0; x < cols; x++) {
    const cell = line.getCell(x);
    if (cell && cell.getWidth() > 0) yield [x, cell.getChars() || " "];
  }
}

/** Every address in the rows that are on display, each once. */
export function linksOnScreen(term: Terminal): Link[] {
  const { viewportY } = term.buffer.active;
  const found = new Map<string, Link>();
  for (let row = 0; row < term.rows; row++)
    for (const { link } of linksAt(term, viewportY + row))
      found.set(link.address, link);
  return [...found.values()];
}
