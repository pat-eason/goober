import { createHash } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "vitest";
import { charcoal } from "./charcoal.ts";
import { COLORS, type ColorToken } from "./palette.ts";

const { colors } = charcoal;

test("a palette has a value for every colour and nothing else", () => {
  expect(Object.keys(colors).sort()).toEqual([...COLORS].sort());
  for (const value of Object.values(colors))
    expect(value).toMatch(/^#[0-9a-f]{6}$/);
});

/** Relative luminance and contrast, as WCAG 2 defines them. */
function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((at) => {
    const value = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(one: ColorToken, other: ColorToken): number {
  const [a = 0, b = 0] = [colors[one], colors[other]]
    .map(luminance)
    .sort((x, y) => y - x);
  return (a + 0.05) / (b + 0.05);
}

test("text can be read on everything it is put on", () => {
  for (const ground of ["ground", "panel", "card", "raised", "well"] as const)
    for (const text of ["ink", "ink-soft", "error"] as const)
      expect(contrast(text, ground), `${text} on ${ground}`).toBeGreaterThan(
        4.5,
      );
  expect(contrast("action-ink", "action")).toBeGreaterThan(4.5);
  for (const mark of ["track", "waiting", "branch"] as const)
    expect(contrast(mark, "panel"), mark).toBeGreaterThan(3);
});

test("amber is for waiting and for nothing else", () => {
  const amber = COLORS.filter((token) => colors[token] === colors.waiting);
  expect(amber).toEqual(["waiting"]);
});

test("the bundled fonts are the files that FONTS.json describes", async () => {
  const dir = join(import.meta.dirname, "../../../../assets/fonts");
  const fonts = JSON.parse(await readFile(join(dir, "FONTS.json"), "utf8"));
  const listed = ["FONTS.json"];
  for (const { family, licence_file, copyright, files } of fonts) {
    const licence = await readFile(join(dir, licence_file), "utf8");
    expect(licence, family).toContain("SIL OPEN FONT LICENSE Version 1.1");
    expect(licence.split("\n")[0]).toBe(copyright);
    listed.push(licence_file);
    for (const { file, sha256 } of files) {
      const bytes = await readFile(join(dir, file));
      const hash = createHash("sha256").update(bytes).digest("hex");
      expect(hash, file).toBe(sha256);
      listed.push(file);
    }
  }
  const found = await readdir(dir, { recursive: true, withFileTypes: true });
  const names = found
    .filter((entry) => entry.isFile() && entry.name !== ".DS_Store")
    .map((entry) => join(entry.parentPath, entry.name).slice(dir.length + 1));
  expect(names.sort()).toEqual(listed.sort());
});
