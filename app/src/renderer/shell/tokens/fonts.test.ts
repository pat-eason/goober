import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { SETTINGS } from "@goober/protocol";
import { expect, test } from "vitest";
import { CODE_FONTS, familyOf, INTERFACE_FONTS } from "./fonts.ts";

// That the files are there, are the right ones and have their licences is for
// scripts/check-fonts.sh.
const fonts: { id: string; use: string; family: string }[] = JSON.parse(
  await readFile(
    join(import.meta.dirname, "../../../../assets/fonts/FONTS.json"),
    "utf8",
  ),
);

test("a family is offered when the app has it, and those of the Mac always", () => {
  const ids = (use: string) =>
    fonts.filter((font) => font.use === use).map(({ id }) => id);
  const offered = (families: readonly { id: string }[]) =>
    families.map(({ id }) => id);
  expect(offered(INTERFACE_FONTS).sort()).toEqual(
    [...ids("interface"), "system"].sort(),
  );
  expect(offered(CODE_FONTS).sort()).toEqual([...ids("code"), "menlo"].sort());
  // The engine stores no others.
  for (const { id } of INTERFACE_FONTS)
    expect(SETTINGS["look.font"].names).toContain(id);
  for (const { id } of CODE_FONTS)
    expect(SETTINGS["look.mono"].names).toContain(id);
});

test("the standard families are there and come first", () => {
  expect(INTERFACE_FONTS[0].id).toBe(SETTINGS["look.font"].default);
  expect(CODE_FONTS[0].id).toBe(SETTINGS["look.mono"].default);
});

test("a family that is chosen and not there is the standard one", () => {
  expect(familyOf(CODE_FONTS, "menlo").name).toBe("Menlo");
  // The engine knows more families than this version of the app may have.
  for (const id of ["no_such_font", ""]) {
    expect(familyOf(INTERFACE_FONTS, id).name).toBe("Figtree");
    expect(familyOf(CODE_FONTS, id).name).toBe("JetBrains Mono");
  }
});
