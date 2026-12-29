import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { SETTINGS } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  CODE_FONTS,
  familyOf,
  INTERFACE_FONTS,
  macFont,
  READING_FONTS,
} from "./fonts.ts";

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
  // They are the ones that the engine stores, in its order.
  expect(offered(INTERFACE_FONTS)).toEqual(SETTINGS["look.font"].names);
  expect(offered(READING_FONTS)).toEqual(SETTINGS["look.reading_font"].names);
  expect(offered(CODE_FONTS)).toEqual(SETTINGS["look.mono"].names);
});

test("the standard families are there and come first", () => {
  expect(INTERFACE_FONTS[0].id).toBe(SETTINGS["look.font"].default);
  expect(READING_FONTS[0].id).toBe(SETTINGS["look.reading_font"].default);
  expect(CODE_FONTS[0].id).toBe(SETTINGS["look.mono"].default);
});

test("a family that is chosen and not there is the standard one", () => {
  expect(familyOf(CODE_FONTS, "menlo").name).toBe("Menlo");
  // An engine of another version may know more families than this app has.
  for (const id of ["no_such_font", ""]) {
    expect(familyOf(INTERFACE_FONTS, id).name).toBe("Figtree");
    expect(familyOf(CODE_FONTS, id).name).toBe("JetBrains Mono");
  }
});

test("a font of the Mac goes between quotes, before the standard one", () => {
  const charter = familyOf(INTERFACE_FONTS, macFont("Charter"));
  expect(charter.name).toBe("Charter");
  expect(charter.stack).toBe(`"Charter", ${INTERFACE_FONTS[0].stack}`);
  expect(familyOf(READING_FONTS, macFont("Charter")).stack).toBe(
    '"Charter", var(--font-interface)',
  );
  // Nothing gets out of the quotes, whoever has written it.
  for (const name of ['", serif; x: "', "a\\", "two\nlines"])
    expect(familyOf(CODE_FONTS, macFont(name))).toBe(CODE_FONTS[0]);
});
