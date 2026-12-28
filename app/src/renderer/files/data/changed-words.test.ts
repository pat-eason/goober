import type { DiffHunk } from "@goober/protocol";
import { expect, test } from "vitest";
import { changedWords } from "./changed-words.ts";
import { rowsOfHunks } from "./lines.ts";

const hunk = (...parts: DiffHunk["parts"]): DiffHunk => ({
  old_start: 1,
  old_lines: 1,
  new_start: 1,
  new_lines: 1,
  section: "",
  parts,
});

/** Each row of a change, with what is marked in it in brackets. */
function marked(removed: string[], added: string[]): string[] {
  const lines = (texts: string[]) => texts.map((text) => `${text}\n`).join("");
  const rows = rowsOfHunks([
    hunk(
      { kind: "context", text: "above\n" },
      { kind: "removed", text: lines(removed) },
      { kind: "added", text: lines(added) },
      { kind: "context", text: "below\n" },
    ),
  ]);
  const of = changedWords(rows);
  return rows.slice(2, -1).map(({ text }, at) => {
    let shown = "";
    let from = 0;
    for (const { start, end } of of(at + 2)) {
      shown += `${text.slice(from, start)}[${text.slice(start, end)}]`;
      from = end;
    }
    return shown + text.slice(from);
  });
}

test("the words that are other ones are marked, on both sides", () => {
  expect(
    marked(
      ["  const wait = retry(job, 60);"],
      ["  const waits = retry(job, 300);"],
    ),
  ).toEqual([
    "  const [wait] = retry(job, [60]);",
    "  const [waits] = retry(job, [300]);",
  ]);
  // Also of a short line, when half of it is still there.
  expect(marked(["line 50"], ["line fifty"])).toEqual([
    "line [50]",
    "line [fifty]",
  ]);
  // Something was only put in, or only taken out.
  expect(marked(["pay(order)"], ["pay(order, fee)"])).toEqual([
    "pay(order)",
    "pay(order[, fee])",
  ]);
  // How far a line is moved in is a change as well.
  expect(marked(["  return;"], ["    return;"])).toEqual([
    "[  ]return;",
    "[    ]return;",
  ]);
});

test("a line that was written anew has no marks, because all of it is new", () => {
  expect(
    marked(['console.warn("refused");'], ["await db.update(id, { at });"]),
  ).toEqual(['console.warn("refused");', "await db.update(id, { at });"]);
});

test("each line is compared with the one that it was, in their order", () => {
  expect(
    marked(
      ["import { a } from 'a';", "import { b } from 'b';"],
      [
        "import { a, z } from 'a';",
        "const more = 1;",
        "import { b, y } from 'b';",
      ],
    ),
  ).toEqual([
    "import { a } from 'a';",
    "import { b } from 'b';",
    "import { a[, z] } from 'a';",
    "const more = 1;",
    "import { b[, y] } from 'b';",
  ]);
});

test("no character is taken apart", () => {
  expect(marked(["say \u{1F600} to me"], ["say \u{1F601} to me"])).toEqual([
    "say [\u{1F600}] to me",
    "say [\u{1F601}] to me",
  ]);
});

test("many or long lines aren't compared, and don't take their time", () => {
  const many = (word: string) =>
    Array.from({ length: 61 }, (_, at) => `line ${at} is ${word}`);
  expect(marked(many("old"), many("new")).join("")).not.toContain("[");
  const long = "x ".repeat(300);
  expect(marked([`${long}a`], [`${long}b`]).join("")).not.toContain("[");
  // A new file has only lines that were added.
  const rows = rowsOfHunks([
    hunk({ kind: "added", text: "a line\n".repeat(50_000) }),
  ]);
  const of = changedWords(rows);
  const before = performance.now();
  for (let at = 0; at < rows.length; at++) expect(of(at)).toHaveLength(0);
  expect(performance.now() - before).toBeLessThan(2_000);
});
