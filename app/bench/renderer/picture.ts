// What is on the screen of an xterm.js terminal: its cells, and whether the
// characters in them were really drawn.

import type { Terminal } from "@xterm/xterm";
import type { Cell } from "../shared.ts";

/**
 * When the next drawing of `row` (any row if left out) is on screen.
 *
 * xterm.js draws inside an animation frame and reports it right after the draw
 * calls. That frame is shown at the earliest when the next one begins, so the
 * start of the next frame is the time returned.
 */
export function nextPaint(term: Terminal, row?: number): Promise<number> {
  return new Promise((resolve) => {
    const rendered = term.onRender(({ start, end }) => {
      if (row !== undefined && (row < start || row > end)) return;
      rendered.dispose();
      requestAnimationFrame(() => resolve(performance.now()));
    });
  });
}

/** The visible screen, in the form the engine uses. */
export function cellsOf(term: Terminal): Cell[][] {
  const buffer = term.buffer.active;
  const rows: Cell[][] = [];
  for (let y = 0; y < term.rows; y++) {
    const line = buffer.getLine(buffer.baseY + y);
    if (!line) throw new Error(`no line ${y}`);
    const row: Cell[] = [];
    for (let x = 0; x < term.cols; x++) {
      const cell = line.getCell(x);
      if (!cell) throw new Error(`no cell ${x}`);
      const color = (isDefault: boolean, isRgb: boolean, value: number) => {
        if (isDefault) return null;
        return isRgb ? `#${value.toString(16).padStart(6, "0")}` : value;
      };
      const set = [
        cell.isBold(),
        cell.isDim(),
        cell.isItalic(),
        cell.isUnderline(),
        cell.isInverse(),
        cell.isInvisible(),
        cell.isStrikethrough(),
      ];
      row.push([
        cell.getChars() || (cell.getWidth() === 0 ? "" : " "),
        color(cell.isFgDefault(), cell.isFgRGB(), cell.getFgColor()),
        color(cell.isBgDefault(), cell.isBgRGB(), cell.getBgColor()),
        set.reduce((bits, on, bit) => bits | ((on ? 1 : 0) << bit), 0),
      ]);
    }
    rows.push(row);
  }
  return rows;
}

/**
 * Draw everything again and look at the picture: how many characters should be
 * visible, and how many of those are not there. Cells that were parsed prove
 * nothing about that. A pane that does not draw misses all of them.
 * `background` is the colour of an empty cell.
 */
export async function checkPicture(
  term: Terminal,
  background = 0x000000,
): Promise<{ visible: number; missing: number }> {
  return look(term, await takePicture(term), background);
}

/**
 * Print `text` and wait until all of it is on display, without having anything
 * drawn: `checkPicture` does, and that repairs what is looked for here. Returns
 * how many characters are not there after `patience` milliseconds.
 */
export async function printed(
  term: Terminal,
  text: string,
  background: number,
  patience = 10_000,
): Promise<number> {
  let picture: ImageData | undefined;
  const rendered = term.onRender(() => {
    picture = copyOf(webglCanvas(term));
  });
  await new Promise<void>((resolve) => term.write(text, resolve));
  const end = performance.now() + patience;
  let { missing } = look(term, picture, background);
  while (missing > 0 && performance.now() < end) {
    await new Promise((resolve) => setTimeout(resolve, 5));
    ({ missing } = look(term, picture, background));
  }
  rendered.dispose();
  return missing;
}

function look(
  term: Terminal,
  picture: ImageData | undefined,
  background: number,
): { visible: number; missing: number } {
  const { cols, rows } = term;
  let visible = 0;
  let missing = 0;
  for (const [y, row] of cellsOf(term).entries())
    for (const [x, [text, color]] of row.entries()) {
      if (text.trim() === "" || !isBright(color)) continue;
      visible += 1;
      if (!picture || !hasInk(picture, background, x / cols, y / rows, term))
        missing += 1;
    }
  return { visible, missing };
}

/** The one that is not 2D is drawn with WebGL. */
function webglCanvas(term: Terminal): HTMLCanvasElement | undefined {
  const canvases = term.element?.querySelectorAll("canvas") ?? [];
  return [...canvases].find((canvas) => canvas.getContext("2d") === null);
}

/** The picture is only there until the frame ends in which it was drawn. */
function copyOf(canvas: HTMLCanvasElement | undefined): ImageData | undefined {
  if (!canvas) return undefined;
  const { width, height } = canvas;
  const copy = new OffscreenCanvas(width, height).getContext("2d");
  copy?.drawImage(canvas, 0, 0);
  return copy?.getImageData(0, 0, width, height);
}

function takePicture(term: Terminal): Promise<ImageData | undefined> {
  const canvas = webglCanvas(term);
  return new Promise((resolve) => {
    if (!canvas) return resolve(undefined);
    const timer = setTimeout(() => {
      rendered.dispose();
      resolve(undefined);
    }, 2000);
    const last = term.rows - 1;
    const rendered = term.onRender(({ start, end }) => {
      if (start > 0 || end < last) return;
      rendered.dispose();
      clearTimeout(timer);
      resolve(copyOf(canvas));
    });
    term.refresh(0, last);
  });
}

/** Bright enough on a dark background to be found in the picture. */
function isBright(color: Cell[1]): boolean {
  if (typeof color !== "string") return color === null;
  const value = Number.parseInt(color.slice(1), 16);
  return Math.max(value >> 16, (value >> 8) & 0xff, value & 0xff) >= 96;
}

/**
 * Whether any pixel of one cell is brighter than an empty one. `left` and `top`
 * are shares.
 */
function hasInk(
  { data, width, height }: ImageData,
  background: number,
  left: number,
  top: number,
  { cols, rows }: Terminal,
): boolean {
  const empty = [background >> 16, (background >> 8) & 0xff, background & 0xff];
  const x0 = Math.round(left * width);
  const y0 = Math.round(top * height);
  const x1 = Math.round(left * width + width / cols);
  const y1 = Math.round(top * height + height / rows);
  for (let y = y0; y < y1; y++)
    for (let x = x0; x < x1; x++) {
      const at = 4 * (y * width + x);
      for (const [part, dark] of empty.entries())
        if ((data[at + part] ?? 0) > dark + 12) return true;
    }
  return false;
}
