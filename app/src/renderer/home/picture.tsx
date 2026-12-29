// The picture at the top of the home screen. It is decoration, so nothing reads
// it out. While it moves there is one timer, and otherwise there is none: it
// stops as soon as nobody can be looking at it, and shows where it stopped.

import {
  type RefObject,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import type { Picture } from "./day.ts";
import { draw, HEIGHT, RATE, WIDTH } from "./layers.ts";
import { contextOf, useSheet } from "./sheet.tsx";

/** Whole milliseconds, because a timer has no others. */
const TICK = Math.floor(1000 / RATE);

export function HomePicture({
  picture,
  animate,
  isStill,
}: {
  picture: Picture;
  /** The setting. */
  animate: boolean;
  /** The user writes, and nothing moves beside that. */
  isStill: boolean;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const sheet = useSheet(picture);
  const size = usePixels(frame);
  const watched = useWatched(frame);
  const tick = useRef(0);

  useEffect(() => {
    const context = contextOf(canvas.current);
    if (sheet === undefined || !context) return;
    tick.current = 0;
    draw(context, sheet, picture, 0);
  }, [sheet, picture]);

  const moves = animate && !isStill && watched && sheet !== undefined;
  useEffect(() => {
    const context = contextOf(canvas.current);
    if (!moves || !context) return;
    const timer = setInterval(() => {
      tick.current += 1;
      draw(context, sheet, picture, tick.current);
    }, TICK);
    return () => clearInterval(timer);
  }, [moves, sheet, picture]);

  return (
    <div
      className="home-picture"
      ref={frame}
      data-picture={picture}
      data-moves={moves}
      aria-hidden="true"
    >
      <canvas
        ref={canvas}
        width={WIDTH}
        height={HEIGHT}
        hidden={sheet === undefined || size === undefined}
        style={size}
      />
    </div>
  );
}

// Whether somebody can be looking --------------------------------------------------

const LESS = matchMedia("(prefers-reduced-motion: reduce)");

/** This is the window in front, and the Mac has no wish for less motion. */
const isAwake = (): boolean =>
  document.visibilityState === "visible" &&
  document.hasFocus() &&
  !LESS.matches;

function watchAwake(changed: () => void): () => void {
  document.addEventListener("visibilitychange", changed);
  window.addEventListener("focus", changed);
  window.addEventListener("blur", changed);
  LESS.addEventListener("change", changed);
  return () => {
    document.removeEventListener("visibilitychange", changed);
    window.removeEventListener("focus", changed);
    window.removeEventListener("blur", changed);
    LESS.removeEventListener("change", changed);
  };
}

/** The same, and something of the picture is not scrolled away. */
function useWatched(frame: RefObject<HTMLElement | null>): boolean {
  const awake = useSyncExternalStore(watchAwake, isAwake);
  const [inView, setInView] = useState(false);
  useEffect(() => {
    if (!frame.current) return;
    const observer = new IntersectionObserver((entries) => {
      // The last one is how it is now.
      setInView(entries.at(-1)?.isIntersecting ?? false);
    });
    observer.observe(frame.current);
    return () => observer.disconnect();
  }, [frame]);
  return awake && inView;
}

// Its size -------------------------------------------------------------------------

interface Size {
  width: string;
  height: string;
  marginInlineStart: string;
}

/**
 * Each pixel of the picture is a whole number of pixels of the display, as few
 * as cover the frame. Anything in between would smear its pattern of dots.
 */
function usePixels(frame: RefObject<HTMLElement | null>): Size | undefined {
  const [size, setSize] = useState<Size>();
  const last = useRef({ width: 0, window: 0, step: 0 });
  useEffect(() => {
    if (!frame.current) return;
    const observer = new ResizeObserver((entries) => {
      const box = entries.at(-1)?.devicePixelContentBoxSize[0];
      if (!box || box.inlineSize === 0) return;
      const { inlineSize: width, blockSize: height } = box;
      let step = Math.ceil(Math.max(width / WIDTH, height / HEIGHT));
      // The frame gets lower while the text below it gets longer. That is no
      // reason for the picture to change under the eyes of whoever is writing.
      const before = last.current;
      const window = innerHeight * devicePixelRatio;
      if (before.width === width && before.window === window)
        step = Math.max(step, before.step);
      last.current = { width, window, step };
      const px = (pixels: number) => `${pixels / devicePixelRatio}px`;
      setSize({
        width: px(WIDTH * step),
        height: px(HEIGHT * step),
        marginInlineStart: px(Math.floor((width - WIDTH * step) / 2)),
      });
    });
    // It also tells when the window goes to a display with other pixels.
    observer.observe(frame.current, { box: "device-pixel-content-box" });
    return () => observer.disconnect();
  }, [frame]);
  return size;
}
