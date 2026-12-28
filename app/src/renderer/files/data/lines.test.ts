import type { DiffHunk } from "@goober/protocol";
import { expect, test } from "vitest";
import { lineOf, type Row, rowsOfHunks, rowsOfText, widthOf } from "./lines.ts";

const drawn = (rows: Row[]) =>
  rows.map(({ kind, number, text }) => {
    const sign = { line: " ", added: "+", removed: "-", part: "@" }[kind];
    return `${sign}${number} ${text}`;
  });

test("a text is split at its line breaks, and at nothing else", () => {
  expect(drawn(rowsOfText("a\n\nb\u2028c\rd\n"))).toEqual([
    " 1 a",
    " 2 ",
    " 3 b\u2028c\rd",
  ]);
  expect(drawn(rowsOfText("a"))).toEqual([" 1 a"]);
  expect(rowsOfText("")).toEqual([]);
  expect(drawn(rowsOfText("\n"))).toEqual([" 1 "]);
});

const hunk = (it: Partial<DiffHunk>): DiffHunk => ({
  old_start: 1,
  old_lines: 1,
  new_start: 1,
  new_lines: 1,
  section: "",
  parts: [],
  ...it,
});

test("each line of a change has the number that it has in its own file", () => {
  const rows = rowsOfHunks([
    hunk({
      old_start: 10,
      new_start: 12,
      section: "function pay()",
      parts: [
        { kind: "context", text: "a\n" },
        { kind: "removed", text: "b\nc\n" },
        { kind: "added", text: "B\n" },
        { kind: "context", text: "d\n" },
      ],
    }),
    hunk({ old_start: 40, new_start: 41, parts: [] }),
  ]);
  expect(drawn(rows)).toEqual([
    "@12 function pay()",
    " 12 a",
    "-11 b",
    "-12 c",
    "+13 B",
    " 14 d",
    "@41 ",
  ]);
});

test("a file that is gone, and one that doesn't end with a line break", () => {
  const rows = rowsOfHunks([
    hunk({
      new_start: 0,
      new_lines: 0,
      parts: [{ kind: "removed", text: "a\nb" }],
    }),
  ]);
  expect(drawn(rows)).toEqual(["@1 ", "-1 a", "-2 b"]);
  expect(rows.map((row) => "isOpen" in row)).toEqual([false, false, true]);
});

const shown = (...line: Parameters<typeof lineOf>): [string, number] => {
  const [pieces, left] = lineOf(...line);
  return [pieces.map(({ text }) => text).join(""), left];
};

test("hidden_characters: a line is shown with what nobody could see in it", () => {
  expect(shown("\ta\u202Eb\rc\u200Bd\u001B[31m")).toEqual([
    "\ta<U+202E>b<U+000D>c<U+200B>d<U+001B>[31m",
    0,
  ]);
});

test("a long line is cut, and says how much of it is left out", () => {
  const [line, left] = shown("x".repeat(2_000_000));
  expect(line).toHaveLength(1_000);
  expect(left).toBe(1_999_000);
  // No character is taken apart.
  const [picture, rest] = shown(`${"x".repeat(999)}\u{1F600}y`);
  expect(picture).toBe("x".repeat(999));
  expect(rest).toBe(3);
});

test("the widest row says how wide all of them are, with tabs and cut lines", () => {
  const width = (...lines: string[]) => widthOf(rowsOfText(lines.join("\n")));
  expect(width("abc", "abcdef", "a")).toBe(6);
  expect(width("abcdef", "\t\ta")).toBe(9);
  expect(width("x".repeat(5_000), "a")).toBe(1_000);
  expect(widthOf([])).toBe(0);
});
