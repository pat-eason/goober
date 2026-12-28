import { expect, test } from "vitest";
import { compared } from "./compared.ts";

const SIGNS = { line: " ", added: "+", removed: "-", part: "" };
const told = (before: string, now: string): string[] =>
  compared(before, now).map((rows) =>
    rows.map(({ kind, text }) => SIGNS[kind] + text).join("\n"),
  );
const text = (...lines: string[]) => lines.map((line) => `${line}\n`).join("");

test("what is only in one of them, with two lines around it", () => {
  expect(
    told(
      text("a", "b", "c", "d", "e", "f"),
      text("a", "b", "c", "D", "e", "f"),
    ),
  ).toEqual([" b\n c\n-d\n+D\n e\n f"]);
});

test("changes far from each other are apart", () => {
  const many = Array.from({ length: 20 }, (_, at) => `${at}`);
  const now = many.with(0, "first").with(19, "last");
  expect(told(text(...many), text(...now))).toEqual([
    "-0\n+first\n 1\n 2",
    " 17\n 18\n-19\n+last",
  ]);
});

test("nothing is said about two texts with the same lines", () => {
  expect(told("a\nb", "a\nb\n")).toEqual([]);
  expect(told("", "")).toEqual([]);
});

test("all of a text can be new, or gone", () => {
  expect(told("", "a\nb")).toEqual(["+a\n+b"]);
  expect(told("a\nb", "")).toEqual(["-a\n-b"]);
});

test("lines that are there twice keep their order", () => {
  expect(told(text("a", "", "b"), text("a", "", "x", "", "b"))).toEqual([
    " a\n \n+x\n+\n b",
  ]);
});

test("an empty line is no place to begin or to end at", () => {
  expect(
    told(text("a", "", "b", "", "c"), text("a", "", "B", "", "c")),
  ).toEqual([" a\n \n-b\n+B\n \n c"]);
  expect(
    told(text("a", "", "", "b", "", ""), text("a", "", "", "B", "", "")),
  ).toEqual(["-b\n+B"]);
});
