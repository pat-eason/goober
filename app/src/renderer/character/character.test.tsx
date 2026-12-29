import { SETTINGS } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { Character } from "./character.tsx";
import {
  CHARACTERS,
  drawingOf,
  faceOf,
  MOODS,
  PARTS,
  PIXELS,
  pathOf,
  rowsOf,
} from "./drawings.ts";

test("each has 16 rows of 16 pixels, and only letters that are painted", () => {
  for (const name of CHARACTERS) {
    const rows = rowsOf(name);
    expect(rows, name).toHaveLength(PIXELS);
    for (const row of rows) {
      expect(row, name).toHaveLength(PIXELS);
      expect([...row].every((it) => it === "." || it in PARTS)).toBe(true);
    }
    expect(drawingOf(name).map(({ part }) => part)).toContain("body");
  }
});

test("every face is inside of its body, and no two are the same", () => {
  for (const name of CHARACTERS) {
    const rows = rowsOf(name);
    const faces = MOODS.map((mood) => {
      const pixels = faceOf(name, mood);
      expect(pixels.length, `${name} ${mood}`).toBeGreaterThan(0);
      for (const [x, y] of pixels)
        expect(rows[y]?.[x], `${name} ${mood} ${x} ${y}`).not.toBe(".");
      return pathOf(pixels);
    });
    expect(new Set(faces).size, name).toBe(MOODS.length);
  }
});

test("pixels beside each other are one piece", () => {
  expect(
    pathOf([
      [3, 1],
      [2, 1],
      [5, 1],
      [2, 0],
    ]),
  ).toBe("M2 0h1v1h-1zM2 1h2v1h-2zM5 1h1v1h-1z");
});

test("they are the ones that the setting knows, and nothing reads them out", () => {
  expect(SETTINGS["assistant.character"].names).toEqual([...CHARACTERS]);
  const still = renderToStaticMarkup(<Character name="robot" />);
  expect(still).toContain('aria-hidden="true"');
  expect(still).not.toContain("character-steam");
  expect(renderToStaticMarkup(<Character works />)).toContain(
    "character-steam",
  );
});
