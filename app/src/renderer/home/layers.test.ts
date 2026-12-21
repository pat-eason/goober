import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import type { Picture } from "./day.ts";
import {
  draw,
  drawingAt,
  HEIGHT,
  LAYERS,
  type Layer,
  placeAt,
  RATE,
  WIDTH,
} from "./layers.ts";

const pictures = Object.keys(LAYERS) as Picture[];
const layerOf = (picture: Picture, name: string): Layer => {
  const layer = LAYERS[picture].find((layer) => layer.name === name);
  if (!layer) throw new Error(`${picture} has no ${name}`);
  return layer;
};

/** The size of a PNG is at the same place in each of them. */
function sizeOf(picture: Picture): [width: number, height: number] {
  const file = readFileSync(
    new URL(`../../../assets/banners/${picture}.png`, import.meta.url),
  );
  expect(file.subarray(1, 4).toString()).toBe("PNG");
  return [file.readUInt32BE(16), file.readUInt32BE(20)];
}

describe("the artwork", () => {
  test("has three scenes at four times of day", () => {
    const scenes = ["valley", "coast", "lake"];
    const times = ["morning", "afternoon", "evening", "night"];
    expect(pictures.toSorted()).toEqual(
      scenes.flatMap((it) => times.map((time) => `${it}-${time}`)).toSorted(),
    );
  });

  test.each(pictures)("%s has every drawing on its sheet", (picture) => {
    const [width, height] = sizeOf(picture);
    for (const { ax, ay, w, h, frames, hold, name } of LAYERS[picture]) {
      expect(ax + w, name).toBeLessThanOrEqual(width);
      expect(ay + h * frames, name).toBeLessThanOrEqual(height);
      expect([h, frames, hold].every((each) => each > 0)).toBe(true);
    }
    // Something covers all of it, so that nothing of the last step is left.
    const [first] = LAYERS[picture];
    expect(first).toMatchObject({ x: 0, y: 0, w: WIDTH, h: HEIGHT });
  });
});

describe("what moves", () => {
  const seconds = (count: number) => count * RATE;

  test("goes by whole pixels, and comes back to where it began", () => {
    const train = layerOf("coast-morning", "train");
    const places = Array.from({ length: 640 }, (_, tick) =>
      placeAt(train, tick),
    );
    const steps = new Set(
      places.slice(1).map((place, at) => place - (places[at] ?? 0)),
    );
    // One pixel each tick, and once back to the other end.
    expect([...steps].toSorted()).toEqual([-1, 639]);
    expect(placeAt(train, 640)).toBe(placeAt(train, 0));
  });

  test("the train crosses in 53 seconds and the boat in about three minutes", () => {
    const round = (layer: Layer, after: number) =>
      expect(placeAt(layer, seconds(after))).toBeCloseTo(placeAt(layer, 0), -1);
    round(layerOf("coast-night", "train"), 640 / RATE);
    round(layerOf("lake-evening", "boat"), 192);
  });

  test("the picture opens with the train or the boat in view", () => {
    for (const picture of pictures)
      for (const layer of LAYERS[picture])
        if (layer.move === "train" || layer.move === "boat") {
          const x = placeAt(layer, 0);
          expect(x + layer.w, `${picture} ${layer.name}`).toBeGreaterThan(0);
          expect(x, `${picture} ${layer.name}`).toBeLessThan(WIDTH);
        }
  });

  test("a drawing is held for whole ticks, and they begin again", () => {
    const smoke = layerOf("valley-morning", "chimney");
    const drawings = [0, 1, 2, 3, 71, 72].map((tick) => drawingAt(smoke, tick));
    const { ay, h } = smoke;
    expect(drawings).toEqual([ay, ay, ay + h, ay + h, ay + 35 * h, ay]);
  });

  test("the clouds leave no gap, however long it goes on", () => {
    const calls: number[][] = [];
    const canvas = {
      clearRect() {},
      drawImage: (...all: unknown[]) => calls.push(all.slice(5) as number[]),
    } as unknown as CanvasRenderingContext2D;
    const clouds = layerOf("lake-morning", "clouds");
    for (let tick = 0; tick < 960 * 4; tick += 7) {
      calls.length = 0;
      draw(canvas, {} as CanvasImageSource, "lake-morning", tick);
      const [first = 0, second = 0] = calls
        .filter(([, y, , h]) => y === clouds.y && h === clouds.h)
        .map(([x]) => x);
      expect(first).toBeLessThanOrEqual(0);
      expect(second).toBe(first + clouds.w);
      expect(second + clouds.w).toBeGreaterThanOrEqual(WIDTH);
    }
  });
});
