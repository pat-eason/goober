// A line that is cut ends after its last whole letter, so what is left of the room
// is empty. Where something follows, that looks like a space in the name. This moves
// what follows to where the dots end. Nothing else moves: no size changes.

/** How wide the dots are, by the font. */
const dots = new Map<string, number>();
let paper: CanvasRenderingContext2D | null | undefined;

function dotsIn(element: Element): number {
  const { fontWeight, fontSize, fontFamily } = getComputedStyle(element);
  const font = `${fontWeight} ${fontSize} ${fontFamily}`;
  let width = dots.get(font);
  if (width === undefined) {
    paper ??= document.createElement("canvas").getContext("2d");
    if (paper === null) return 0;
    paper.font = font;
    width = paper.measureText("…").width;
    dots.set(font, width);
  }
  return width;
}

/**
 * How much of `room` is empty behind the dots, once as many characters are there as
 * fit. `widthTo` is how wide the first so many of them are.
 */
export function leftOver(
  widthTo: (count: number) => number,
  length: number,
  room: number,
  dots: number,
): number {
  if (widthTo(length) <= room) return 0;
  let [fits, isTooMuch] = [0, length];
  while (isTooMuch - fits > 1) {
    const half = (fits + isTooMuch) >> 1;
    if (widthTo(half) <= room - dots) fits = half;
    else isTooMuch = half;
  }
  // With no room for a letter there are only dots, and they can be cut as well.
  return fits === 0 ? 0 : room - dots - widthTo(fits);
}

function gapAfter(start: Element): number {
  const text = start.firstChild;
  if (!(text instanceof Text)) return 0;
  const some = document.createRange();
  some.setStart(text, 0);
  const widthTo = (count: number) => {
    some.setEnd(text, count);
    return some.getBoundingClientRect().width;
  };
  const { width } = start.getBoundingClientRect();
  return leftOver(widthTo, text.length, width, dotsIn(start));
}

let sizes: ResizeObserver | undefined;

/** Keeps what comes after `start` close to it, whatever its width becomes. */
export function closeGap(start: Element): () => void {
  sizes ??= new ResizeObserver((entries) => {
    // First all that is measured, or each change would have the next one wait.
    const gaps = entries.map(({ target }) => gapAfter(target));
    entries.forEach(({ target }, at) => {
      const end = target.nextElementSibling;
      if (end instanceof HTMLElement)
        end.style.setProperty("inset-inline-end", `${gaps[at] ?? 0}px`);
    });
  });
  const observer = sizes;
  observer.observe(start);
  return () => observer.unobserve(start);
}
