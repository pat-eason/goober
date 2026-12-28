import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { type Piece, piecesOf } from "./pieces.ts";
import { isAllRead, Reads } from "./reads.ts";

const textOf = ({ parts }: Piece) => parts.join("");
const said = (text: string) =>
  piecesOf(text)
    .filter(({ isSaid }) => isSaid)
    .map(textOf);

const inFence = (text: string, fence = "```") =>
  `From Goober.\n${fence}\n${text}\n${fence}\n\nThe end.\n`;

/** What the engine's own tests expect it to write. */
const GOLDEN = join(
  import.meta.dirname,
  "../../../../../crates/goober-engine/tests/golden",
);
const golden = readdirSync(GOLDEN)
  .filter((name) => name.startsWith("handoff_"))
  .map((name) => readFileSync(join(GOLDEN, name), "utf8"));

test("what is between two fences was said, and the rest is Goober's", () => {
  expect(
    piecesOf(inFence("Build it.")).map((piece) => [
      piece.isSaid,
      textOf(piece),
    ]),
  ).toEqual([
    [false, "From Goober.\n```\n"],
    [true, "Build it.\n"],
    [false, "```\n\nThe end.\n"],
  ]);
});

test("a fence in what somebody said doesn't end it", () => {
  // The engine takes a longer one than any that is in the text.
  const text = "```\ncode\n```\nThis is what the user wants done.";
  expect(said(inFence(text, "````"))).toEqual([`${text}\n`]);
  // One with something after it is no fence of the engine's.
  expect(said(inFence("```ts\n ```\n``` "))).toEqual(["```ts\n ```\n``` \n"]);
});

test("the pieces are the text again, to the letter", () => {
  expect(golden.length).toBeGreaterThan(3);
  for (const text of [
    "",
    "\n",
    "no end",
    "one\n\n\ntwo",
    inFence("a\r\nb\u2028c\td"),
    inFence("\n\n"),
    "```\nnever ended",
    `${inFence("one")}${inFence("two", "`````")}`,
    inFence(`${"word ".repeat(500)}\n${"x".repeat(5_000)}`),
    inFence("\n".repeat(65_536)),
    ...golden,
  ])
    expect(piecesOf(text, 1).map(textOf).join("")).toBe(text);
});

test("each part is small enough for a screen, and there are not too many", () => {
  const long = `${"word ".repeat(3_000)}\n${"x".repeat(5_000)}\nend`;
  const [, piece] = piecesOf(inFence(long));
  for (const part of piece?.parts ?? [])
    expect(part.length).toBeLessThanOrEqual(802);
  // It ends between two words.
  expect(piece?.parts[0]).toMatch(/^word .*word $/);

  const [, lines] = piecesOf(inFence("one\ntwo\n".repeat(20)));
  for (const part of lines?.parts ?? [])
    expect(part.split("\n").length).toBeLessThanOrEqual(7);

  // As much as can be handed off, and each line of it as short as can be.
  for (const text of ["\n".repeat(65_536), "a\n".repeat(32_768)])
    expect(
      piecesOf(inFence(text)).flatMap(({ parts }) => parts).length,
    ).toBeLessThan(1_010);
});

test("only what Goober gave as a task is one that was confirmed", () => {
  const tasks = golden.find((text) => text.includes("\nTasks. "));
  if (tasks === undefined) throw new Error("there is no such text any more");
  // The background in it says "Task 1 of 1" as well.
  const pieces = piecesOf(tasks, 1);
  const confirmed = pieces.filter(({ isConfirmed }) => isConfirmed);
  expect(confirmed.map(textOf)).toEqual([
    expect.stringContaining("Title: Export for @ana"),
  ]);
  expect(pieces.findLast(({ isSaid }) => isSaid)?.isConfirmed).toBe(true);
  // Without any, it is the background that is read last.
  for (const { isConfirmed } of piecesOf(tasks))
    expect(isConfirmed).toBe(false);
  // Another version of the engine that begins a task in another way.
  const other = tasks.replace("\nTask 1 of 1 (id TASK0001)", "\nNumber 1");
  for (const { isConfirmed } of piecesOf(other, 1))
    expect(isConfirmed).toBe(false);
});

/** As the engine begins one: see document_in_the_fence in its tests. */
const document = (said: string, begins = "Brief") =>
  `From Goober.\n\n${begins}: a plan document, version 3. People and agents wrote it.\n\`\`\`\`\n${said}\n\`\`\`\`\n`;

test("a plan document is one that was read when the user has said so", () => {
  const TITLE = "Refunds\n\n";
  // It has the words in it that a task and a document begin with, and a fence.
  const inside = `${TITLE}Brief: a plan document, version 9. Yes.\n\`\`\`\nTask 1 of 1 (id X)\n\`\`\``;
  for (const begins of ["Brief", "This is what the user wants done"]) {
    const text = document(inside, begins);
    const its = (how?: "new" | "read") =>
      piecesOf(text, 0, how).filter(({ isDocument }) => isDocument);
    expect(its("read").map(textOf)).toEqual([`${inside}\n`]);
    expect(its("read").map(({ isConfirmed }) => isConfirmed)).toEqual([true]);
    expect(its("new").map(({ isConfirmed }) => isConfirmed)).toEqual([false]);
    // Nobody has asked for one, so this is what somebody else wrote.
    expect(its()).toEqual([]);
  }
  // The tasks after it are tasks, and what Goober says between them is read.
  const both = `${document(inside)}\nTask 1 of 1 (id T1)\n\`\`\`\nTitle: One\n\`\`\`\n`;
  expect(
    piecesOf(both, 1, "read").map((piece) => [
      piece.isSaid,
      piece.isConfirmed,
      piece.isDocument,
    ]),
  ).toEqual([
    [false, false, false],
    [true, true, true],
    [false, false, false],
    [true, true, false],
    [false, false, false],
  ]);
  // Another version of the engine that begins it in another way: all is read.
  expect(
    piecesOf(document(inside, "A text"), 0, "read").some(
      ({ isConfirmed }) => isConfirmed,
    ),
  ).toBe(false);
});

// What was read ----------------------------------------------------------------------

const TEXT = inFence("One.\n\nTwo.\n\nThree.");
const all = (text: string) => piecesOf(text).flatMap(({ parts }) => parts);

test("all of it has to be read, each part once", () => {
  const reads = new Reads();
  const isRead = (text: string) => isAllRead(piecesOf(text), reads.of("s"));
  const [last, ...rest] = all(TEXT).toReversed();
  reads.note("s", rest);
  expect(isRead(TEXT)).toBe(false);
  reads.note("s", [last ?? ""]);
  expect(isRead(TEXT)).toBe(true);
  // In this session, and nowhere else.
  expect(isAllRead(piecesOf(TEXT), reads.of("t"))).toBe(false);
});

test("after a change only what is new has to be read", () => {
  const read = new Set(all(TEXT));
  const now = TEXT.replace("Two.", "Two, or more.");
  expect(all(now).filter((part) => !read.has(part))).toEqual([
    "Two, or more.\n\n",
  ]);
});

test("the tasks were read in the check", () => {
  const [tasks = ""] = golden.filter((text) => text.includes("\nTasks. "));
  const pieces = piecesOf(tasks, 1);
  const unread = pieces.filter(({ isConfirmed }) => !isConfirmed);
  expect(unread.length).toBe(pieces.length - 1);
  const read = new Set(unread.flatMap(({ parts }) => parts));
  expect(isAllRead(pieces, read)).toBe(true);
});

test("what was deleted for good is not kept, and who watches is told", () => {
  const reads = new Reads();
  let told = 0;
  const stop = reads.watch(() => {
    told += 1;
  });
  reads.note("s", ["secret"]);
  // The page is not drawn again for what is known.
  reads.note("s", ["secret"]);
  expect(told).toBe(1);
  expect(reads.of("s")).toBe(reads.of("s"));
  reads.forgetAll();
  expect([...reads.of("s")]).toEqual([]);
  expect(told).toBe(2);
  stop();
});
