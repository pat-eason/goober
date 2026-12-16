import { expect, test } from "vitest";
import { bracketed, inspectPaste, previewOf } from "./paste.ts";

test("a plain word goes in as it is, and nobody is asked", () => {
  for (const text of ["git status", "a\tb", "Grüße, 漢字 👩‍💻 ✌️", ""])
    expect(inspectPaste(text)).toEqual({
      text,
      lines: 1,
      removed: 0,
      hidden: 0,
      ask: false,
    });
});

test.each([
  ["one line and Return", "ls\n", "ls\r", 1],
  ["line ends of every kind", "a\r\nb\nc\rd", "a\rb\rc\rd", 4],
  ["empty lines", "a\n\nb", "a\r\rb", 3],
])("line breaks are shown first: %s", (_, copied, text, lines) => {
  expect(inspectPaste(copied)).toMatchObject({ text, lines, ask: true });
});

test("a sequence that ends the paste early is no sequence any more", () => {
  const paste = inspectPaste("safe\x1b[201~\nrm -rf x\n");
  expect(paste).toMatchObject({
    text: "safe[201~\rrm -rf x\r",
    removed: 1,
    ask: true,
  });
  const sent = bracketed(paste.text, true);
  expect(sent.split("\x1b")).toHaveLength(3);
  expect(sent.startsWith("\x1b[200~")).toBe(true);
  expect(sent.endsWith("\x1b[201~")).toBe(true);
  // The other way to write the start of a sequence, and it needs no escape.
  expect(inspectPaste("a\u{9b}201~b").text).toBe("a201~b");
});

test("every control character but tab and line ends is taken out", () => {
  const all = Array.from({ length: 0xa0 }, (_, i) => String.fromCharCode(i));
  const { text, removed } = inspectPaste(all.join(""));
  const printable = all.slice(0x20, 0x7f).join("");
  expect(text).toBe(`\t\r\r${printable}`);
  expect(removed).toBe(0x20 - 3 + 1 + 0x20);
});

test("what nobody would see is pointed out, and stays", () => {
  const copied = "a\u{202e}b\u{200b}c\u{e0041}";
  const paste = inspectPaste(copied);
  expect(paste).toMatchObject({ text: copied, hidden: 3, ask: true });
  expect(previewOf(paste).shown).toBe("a<U+202E>b<U+200B>c<U+E0041>");
  // A blank that counts as a letter, and a joiner that joins nothing.
  expect(inspectPaste("rm \u{3164}a\u{200d}b")).toMatchObject({ hidden: 2 });
});

test("the preview is the beginning, however much there is", () => {
  const long = previewOf(inspectPaste("x".repeat(1_000_000)));
  expect(long.shown).toHaveLength(4_000);
  expect(long.more).toBe(true);
  const many = previewOf(inspectPaste("line\n".repeat(100)));
  expect(many.shown.split("\n")).toHaveLength(40);
  expect(many.more).toBe(true);
  expect(previewOf(inspectPaste("a\nb"))).toEqual({
    shown: "a\nb",
    more: false,
  });
});
