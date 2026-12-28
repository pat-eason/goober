// Going from reading a document to writing in it, and back, with the same words in
// the same place on the screen. What is read and what is written have the same
// lines, so a line is what both of them know.

import { linesOfBlocks, placeOfLine } from "./data/outline.ts";

interface Spot {
  /** The document that it is for. */
  id: string;
  /** Counted from 0. */
  line: number;
  /** How far below the top of what is seen that line begins, in pixels. */
  below: number;
  /** For a new one, which has no line yet: which of its fields comes first. */
  begins?: "title" | "text";
}

let wanted: Spot | undefined;

/** Somebody has clicked, and goes on there. The keyboard goes with them. */
export const goOnAt = (spot: Spot): void => {
  wanted = spot;
};

/** The same for one that is new, by its key. */
export const beginAt = (key: string, begins: "title" | "text"): void =>
  goOnAt({ id: key, line: 0, below: 0, begins });

/** Undefined when nobody is on the way to this document. */
export function takeSpot(id: string | undefined): Spot | undefined {
  if (wanted === undefined || wanted.id !== id) return undefined;
  const spot = wanted;
  wanted = undefined;
  return spot;
}

const boxOf = (element: Element): Element | null => element.closest(".plan");

/** Where what is read begins, below what stays at the top. */
function topOf(element: Element): number {
  const box = boxOf(element)?.getBoundingClientRect().top ?? 0;
  const head = element.closest("section")?.querySelector(".doc-head");
  if (!head) return box;
  const { bottom, top } = head.getBoundingClientRect();
  return top <= box + 1 ? bottom : box;
}

const scrollBy = (element: Element, by: number): void => {
  const box = boxOf(element);
  if (box) box.scrollTop += by;
};

// What is read --------------------------------------------------------------------

/** `text` is what is drawn in it, one element for each part. */
export function spotRead(shown: Element, text: string): Omit<Spot, "id"> {
  const top = topOf(shown);
  const parts = [...shown.children];
  const first = parts.findIndex(
    (part) => part.getBoundingClientRect().bottom > top,
  );
  const at = first < 0 ? parts.length - 1 : first;
  const line = linesOfBlocks(text)[at] ?? 0;
  const part = parts[at]?.getBoundingClientRect().top ?? top;
  return { line, below: part - top };
}

export function readAt(shown: Element, text: string, spot: Spot): void {
  const lines = linesOfBlocks(text);
  const at = Math.max(
    0,
    lines.findLastIndex((line) => line <= spot.line),
  );
  const part = shown.children[at];
  if (part)
    scrollBy(
      shown,
      part.getBoundingClientRect().top - topOf(shown) - spot.below,
    );
}

// What is written ------------------------------------------------------------------

/** What makes its lines break where they do. */
const SAME = [
  "border",
  "boxSizing",
  "direction",
  "font",
  "letterSpacing",
  "lineHeight",
  "overflowWrap",
  "padding",
  "tabSize",
  "width",
  "wordBreak",
] as const;

/** A field says nothing of where its lines are, so this lays them out once more. */
function laidOut<T>(
  field: HTMLTextAreaElement,
  read: (topAt: (place: number) => number) => T,
): T {
  const copy = document.createElement("div");
  const style = getComputedStyle(field);
  for (const name of SAME) copy.style[name] = style[name];
  copy.style.position = "absolute";
  copy.style.visibility = "hidden";
  copy.style.whiteSpace = "pre-wrap";
  // With something at its very end that has a place as well.
  const text = document.createTextNode(`${field.value}\u200b`);
  copy.append(text);
  field.after(copy);
  const range = document.createRange();
  const top = copy.getBoundingClientRect().top;
  try {
    return read((place) => {
      range.setStart(text, place);
      range.setEnd(text, place + 1);
      const [first] = range.getClientRects();
      return (first?.top ?? top) - top;
    });
  } finally {
    copy.remove();
  }
}

export function spotWritten(field: HTMLTextAreaElement): Omit<Spot, "id"> {
  const { value } = field;
  const count = value.split("\n").length;
  const from = topOf(field) - field.getBoundingClientRect().top;
  return laidOut(field, (topAt) => {
    let [low, high] = [0, count - 1];
    while (low < high) {
      const middle = Math.floor((low + high) / 2);
      if (topAt(placeOfLine(value, middle)) >= from) high = middle;
      else low = middle + 1;
    }
    return { line: low, below: topAt(placeOfLine(value, low)) - from };
  });
}

/** With the caret there, so that the first key changes what was looked at. */
export function writeAt(field: HTMLTextAreaElement, spot: Spot): void {
  const place = placeOfLine(field.value, spot.line);
  field.focus({ preventScroll: true });
  field.setSelectionRange(place, place);
  const top = laidOut(field, (topAt) => topAt(place));
  scrollBy(
    field,
    field.getBoundingClientRect().top + top - topOf(field) - spot.below,
  );
}
