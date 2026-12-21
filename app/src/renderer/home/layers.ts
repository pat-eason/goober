// How a picture of the home screen moves. It is made of layers, and each of them
// is a strip of drawings on the sheet of the picture. Everything goes in steps:
// a drawing is held for whole ticks, and what moves does so by whole pixels.
//
// layers.json comes with the artwork in assets/banners. Its order is the order
// in which the layers are drawn.

import type { Picture } from "./day.ts";
import layers from "./layers.json" with { type: "json" };

/** The size of every picture. */
export const WIDTH = 480;
export const HEIGHT = 180;
/** Ticks in one second. */
export const RATE = 12;

type Move = "clouds" | "birds" | "train" | "boat";

export interface Layer {
  name: string;
  /** Where it is in the picture before it moves. */
  x: number;
  y: number;
  /** The size of one drawing. */
  w: number;
  h: number;
  /** How many drawings there are, one below the other, and the ticks of each. */
  frames: number;
  hold: number;
  move: Move | null;
  /** Seconds that it is on its way already when the picture opens, negative. */
  delay: number;
  /** Where its first drawing is on the sheet. */
  ax: number;
  ay: number;
}

export const LAYERS = layers as Record<Picture, readonly Layer[]>;

interface Path {
  /** Pixels until it begins again. */
  length: number;
  /** Ticks that each pixel takes. */
  hold: number;
  /** Where it begins, from where the layer is. */
  from: number;
  /** Against the way in which one reads, or along with it. */
  way: 1 | -1;
}

const PATHS: Record<Move, Path> = {
  clouds: { length: 960, hold: 4, from: 0, way: -1 },
  birds: { length: 600, hold: 2, from: -120, way: 1 },
  train: { length: 640, hold: 1, from: 256, way: -1 },
  boat: { length: 576, hold: 4, from: -200, way: 1 },
};

/** Where a layer is after so many ticks. */
export function placeAt({ x, move, delay }: Layer, tick: number): number {
  if (move === null) return x;
  const { length, hold, from, way } = PATHS[move];
  const gone = Math.floor((tick - delay * RATE) / hold) % length;
  return x + from + way * gone;
}

/** Where its drawing is on the sheet then. */
export const drawingAt = (
  { ay, h, frames, hold }: Layer,
  tick: number,
): number => ay + (Math.floor(tick / hold) % frames) * h;

type Canvas = Pick<CanvasRenderingContext2D, "clearRect" | "drawImage">;

/** Draw a picture as it is after so many ticks. */
export function draw(
  canvas: Canvas,
  sheet: CanvasImageSource,
  picture: Picture,
  tick: number,
): void {
  canvas.clearRect(0, 0, WIDTH, HEIGHT);
  for (const layer of LAYERS[picture]) {
    const { ax, y, w, h, move } = layer;
    const x = placeAt(layer, tick);
    const top = drawingAt(layer, tick);
    canvas.drawImage(sheet, ax, top, w, h, x, y, w, h);
    // The clouds go all the way round, so a second one follows the first.
    if (move === "clouds")
      canvas.drawImage(sheet, ax, top, w, h, x + w, y, w, h);
  }
}
