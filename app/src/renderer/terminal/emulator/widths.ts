// How many cells a character takes.
//
// Everybody has to agree on that: the program, which places its text by it, the
// engine's screen, and this one. xterm.js counts an emoji as one cell by
// itself, which is how it was in 2007. Its add-on knows Unicode 11. The engine
// and most programs know a later one, so what became wide since is added here.

import { Unicode11Addon } from "@xterm/addon-unicode11";
import type { IUnicodeVersionProvider, Terminal } from "@xterm/xterm";

/**
 * Wide in unicode-width 0.2.3, which the engine uses, and not in Unicode 11.
 * In order, the first and the last of each range.
 */
const WIDE_SINCE: readonly (readonly [number, number])[] = [
  [0x2630, 0x2637],
  [0x268a, 0x268f],
  [0x2ffc, 0x2fff],
  [0x31bb, 0x31bf],
  [0x31e4, 0x31e5],
  [0x31ef, 0x31ef],
  [0x4dc0, 0x4dff],
  [0x16ff2, 0x16ff6],
  [0x187f8, 0x187ff],
  [0x18af3, 0x18cda],
  [0x18cff, 0x18d20],
  [0x18d80, 0x18df2],
  [0x18e00, 0x19191],
  [0x191a0, 0x191d2],
  [0x1aff0, 0x1affe],
  [0x1b11f, 0x1b128],
  [0x1b132, 0x1b168],
  [0x1d300, 0x1d376],
  [0x1f1ae, 0x1f1ae],
  [0x1f6d6, 0x1f6d9],
  [0x1f6dc, 0x1f6df],
  [0x1f6fb, 0x1f6fc],
  [0x1f7da, 0x1f7da],
  [0x1f7f0, 0x1f7f0],
  [0x1f90c, 0x1f90c],
  [0x1f972, 0x1f972],
  [0x1f977, 0x1f979],
  [0x1f9a3, 0x1f9a4],
  [0x1f9ab, 0x1f9ad],
  [0x1f9cb, 0x1f9cc],
  [0x1fa74, 0x1faff],
];

const FIRST = WIDE_SINCE[0]?.[0] ?? 0;

function isWideSince(code: number): boolean {
  if (code < FIRST) return false;
  let low = 0;
  let high = WIDE_SINCE.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const [first, last] = WIDE_SINCE[middle] as readonly [number, number];
    if (code < first) high = middle - 1;
    else if (code > last) low = middle + 1;
    else return true;
  }
  return false;
}

/** The add-on keeps its table to itself, and only gives it to a terminal. */
function unicode11(): IUnicodeVersionProvider {
  let table: IUnicodeVersionProvider | undefined;
  const register = (provider: IUnicodeVersionProvider) => {
    table = provider;
  };
  new Unicode11Addon().activate({ unicode: { register } } as never);
  if (table === undefined) throw new Error("the add-on registered nothing");
  return table;
}

const VERSION = "goober";

let shared: IUnicodeVersionProvider | undefined;

/** One table is enough for all terminals. */
function widths(): IUnicodeVersionProvider {
  if (shared === undefined) {
    const before = unicode11();
    // Its other method asks for the width of a character with this one.
    shared = Object.assign(Object.create(before), {
      version: VERSION,
      wcwidth: (code: number) => (isWideSince(code) ? 2 : before.wcwidth(code)),
    }) as IUnicodeVersionProvider;
  }
  return shared;
}

export function setWidths({ unicode }: Terminal): void {
  unicode.register(widths());
  unicode.activeVersion = VERSION;
}
