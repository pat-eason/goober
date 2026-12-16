import { expect, test } from "vitest";
import { endOf, plainLog } from "./log-text.ts";

const ESC = "\x1b";

test.each([
  ["colours", `${ESC}[1;31mred${ESC}[0m text`, "red text"],
  ["a title", `${ESC}]0;rm -rf /\x07ok`, "ok"],
  ["the clipboard", `${ESC}]52;c;AAAA${ESC}\\ok`, "ok"],
  [
    "a link",
    `${ESC}]8;;https://evil.example/${ESC}\\text${ESC}]8;;\x07`,
    "text",
  ],
  ["a question", `${ESC}[6n${ESC}P$qm${ESC}\\ok`, "ok"],
  ["clearing the screen", `before${ESC}[2J${ESC}[Hafter`, "beforeafter"],
  ["the short way to write them", "\u{9b}31mred", "red"],
  ["one that was cut off", `text${ESC}[3`, "text"],
  ["an unfinished title", `text${ESC}]0;tit`, "text"],
  ["one that would hide the rest", `${ESC}]0;a\nerror\n`, "0;a\nerror\n"],
  ["a progress bar", "10%\r50%\r100%\ndone", "100%\ndone"],
  ["a bar that was cleared", "50%\r\nnext", "50%\nnext"],
  ["a spinner", "|\b/\b-\bok", "ok"],
  ["what reorders text", "a\u{202e}b", "a[U+202E]b"],
  ["what is not seen", "a\u{200b}b\u{0}", "a[U+200B]b[U+0000]"],
])("%s", (_, printed, shown) => {
  expect(plainLog(printed)).toBe(shown);
});

test("text in any language, emoji and tabs stay", () => {
  const text = "漢字\t👩‍💻 ✔️ ok\n";
  expect(plainLog(text)).toBe(text);
});

test("the end of a long log, and how much comes before", () => {
  const text = Array.from({ length: 10 }, (_, i) => `line ${i}\n`).join("");
  expect(endOf(text, 2)).toEqual({ shown: "line 8\nline 9\n", before: 8 });
  expect(endOf(text, 10)).toEqual({ shown: text, before: 0 });
  expect(endOf("a\nb", 1)).toEqual({ shown: "b", before: 1 });
  expect(endOf("", 3)).toEqual({ shown: "", before: 0 });
});
