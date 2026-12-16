import { HIDDEN_CHARACTERS } from "@goober/protocol";
import { expect, test } from "vitest";
import { marked } from "./names.tsx";

test("characters that nobody sees are written out", () => {
  for (const [path, shown] of [
    ["/plain/caf\u{e9}/\u{1f33f}", "/plain/caf\u{e9}/\u{1f33f}"],
    ["/a\u{202e}b", "/a<U+202E>b"],
    ["/a\u{200b}", "/a<U+200B>"],
    ["/a\u{e0041}b", "/a<U+E0041>b"],
    ["/a\nb", "/a<U+000A>b"],
    ["/a\u{2068}b\u{2069}", "/a<U+2068>b<U+2069>"],
  ] as const)
    expect(marked(path)).toBe(shown);
});

test("every character of the engine's list is", () => {
  for (const [first, last] of HIDDEN_CHARACTERS)
    for (const each of [first, last])
      expect(marked(`a${String.fromCodePoint(each)}b`)).toMatch(
        /^a<U\+[0-9A-F]{4,5}>b$/,
      );
});
