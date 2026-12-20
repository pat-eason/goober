import { HIDDEN_CHARACTERS } from "@goober/protocol";
import { expect, test } from "vitest";
import { parts, unhidden } from "./hidden.ts";

test("hidden characters are shown as what they are", () => {
  for (const [text, expected] of [
    ["abc", "abc"],
    ["a\u{202e}b", "a<U+202E>b"],
    ["a\u{200b}b\u{feff}", "a<U+200B>b<U+FEFF>"],
    ["\u{2066}x\u{2069}", "<U+2066>x<U+2069>"],
    ["\u{e0041}\u{e0042}", "<U+E0041><U+E0042>"],
    ["a\u{3164}b\u{2800}", "a<U+3164>b<U+2800>"],
    ["a\u{1b}[31m\u{0}", "a<U+001B>[31m<U+0000>"],
    ["\u{d800}", "<U+D800>"],
    ["a\tb\nc", "a\tb\nc"],
    // What belongs to how something is written stays.
    ["\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}", undefined],
    ["\u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}", undefined],
    ["\u{2764}\u{fe0f}\u{200d}\u{1f525}", undefined],
    ["1\u{fe0f}\u{20e3}", undefined],
    ["\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}", undefined],
    ["\u{915}\u{94d}\u{200d}\u{937}", undefined],
    // And the same characters where they belong to nothing.
    ["a\u{200d}b", "a<U+200D>b"],
    ["\u{200d}a", "<U+200D>a"],
    ["\u{1f468}\u{200d}a", "\u{1f468}<U+200D>a"],
    ["a\u{fe0f}", "a<U+FE0F>"],
  ] as const)
    expect(unhidden(text)).toBe(expected ?? text);
});

test("every character of the engine's list is", () => {
  for (const [first, last] of HIDDEN_CHARACTERS)
    for (let each = first; each <= last; each++)
      expect(parts(`a${String.fromCodePoint(each)}b`)).toHaveLength(3);
});

test("a place with one line shows line breaks too", () => {
  expect(unhidden("a\n\tb", "")).toBe("a<U+000A><U+0009>b");
});
