import type { FoundLine, FoundLines } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { foundIn, notSearched } from "../words.ts";

vi.stubGlobal("window", { goober: { onStatus() {} } });
let hear: (message: unknown) => void = () => {};
vi.mock("../../nav/data/workspace.ts", () => ({
  listen: (listener: typeof hear) => {
    hear = listener;
  },
}));
const { Finder, finderOf, isLine, markedIn, pickedText, rowsOf } = await import(
  "./find.ts"
);

const line = (path: string, line: number, text: string): FoundLine => ({
  path,
  line,
  text,
  cut_before: false,
  cut_after: false,
});
const found = (
  lines: FoundLine[],
  more: Partial<FoundLines> = {},
): FoundLines => ({ lines, files: 9, left_out: 0, end: "all", ...more });

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

/** With what is asked, and the answers in the hands of the test. */
function scene() {
  const asked: { text: string; answer: (it: FoundLines | Error) => void }[] =
    [];
  const finder = new Finder(
    (text) =>
      new Promise((done, fail) =>
        asked.push({
          text,
          answer: (it) => (it instanceof Error ? fail(it) : done(it)),
        }),
      ),
  );
  const answer = async (at: number, it: FoundLines | Error) => {
    asked[at]?.answer(it);
    await vi.advanceTimersByTimeAsync(0);
  };
  return { asked, finder, answer };
}

test("it looks once the typing pauses, and only for what was typed last", async () => {
  const { asked, finder, answer } = scene();
  for (const text of ["d", "de", "del"]) finder.type(text);
  await vi.advanceTimersByTimeAsync(200);
  expect(asked.map(({ text }) => text)).toEqual(["del"]);
  // What comes for the text before that is not shown.
  finder.type("deliver");
  await vi.advanceTimersByTimeAsync(200);
  await answer(0, found([line("a.ts", 1, "del")]));
  expect(finder.seen().answer).toBeUndefined();
  await answer(1, found([line("a.ts", 2, "deliver")]));
  expect(finder.seen().answer?.text).toBe("deliver");
  expect(finder.seen().isSlow).toBe(false);
});

test("without a text it is as if nobody had asked", async () => {
  const { asked, finder, answer } = scene();
  finder.type("a");
  await vi.advanceTimersByTimeAsync(200);
  finder.type(" ");
  await answer(0, found([line("a.ts", 1, "a")]));
  await vi.advanceTimersByTimeAsync(1_000);
  expect(asked).toHaveLength(1);
  expect(finder.seen()).toMatchObject({ text: " ", isSlow: false });
  expect(finder.seen().answer).toBeUndefined();
  finder.again();
  expect(asked).toHaveLength(1);
});

test("a change in the folder is said, and moves nothing", async () => {
  const { asked, finder, answer } = scene();
  finder.refresh();
  expect(finder.seen().isOld).toBe(false);
  finder.type("a");
  await vi.advanceTimersByTimeAsync(200);
  await answer(0, found([line("a.ts", 1, "a")]));
  finder.go("1 a.ts");
  finder.close("a.ts", true);
  finder.refresh();
  await vi.advanceTimersByTimeAsync(5_000);
  expect(finder.seen()).toMatchObject({ isOld: true, current: "1 a.ts" });
  expect(asked).toHaveLength(1);
  // The same text again leaves the user where they are.
  finder.again();
  expect(finder.seen().isOld).toBe(false);
  // It can have been too late for this answer.
  finder.refresh();
  await answer(1, found([line("a.ts", 1, "a"), line("b.ts", 1, "a")]));
  expect(finder.seen()).toMatchObject({ isOld: true, current: "1 a.ts" });
  expect([...finder.seen().closed]).toEqual(["a.ts"]);
});

test("a problem takes the place of what was there", async () => {
  const { finder, answer } = scene();
  finder.type("a");
  await vi.advanceTimersByTimeAsync(600);
  expect(finder.seen().isSlow).toBe(true);
  await answer(0, new Error("no"));
  expect(finder.seen()).toMatchObject({ answer: undefined, isSlow: false });
  expect(finder.seen().problem).toBeInstanceOf(Error);
});

test("the lines are below their file, unless they are put away", () => {
  const answer = {
    text: "fee",
    found: found([
      line("src/a.ts", 3, "fee"),
      line("src/a.ts", 9, "  Fee(fee)"),
      line("b.ts", 1, "a fee"),
    ]),
  };
  const drawn = (closed: string[]) =>
    rowsOf(answer, new Set(closed)).map((row) =>
      isLine(row) ? `${row.line} ${row.text.text}` : `${row.path} ${row.count}`,
    );
  expect(drawn([])).toEqual([
    "src/a.ts 2",
    "3 fee",
    "9 Fee(fee)",
    "b.ts 1",
    "1 a fee",
  ]);
  expect(drawn(["src/a.ts"])).toEqual(["src/a.ts 2", "b.ts 1", "1 a fee"]);
  const keys = rowsOf(answer, new Set()).map(({ key }) => key);
  expect(new Set(keys).size).toBe(keys.length);
});

/** The letters that are marked, in brackets. */
function drawn(it: FoundLine, wanted: string): string {
  const { text, marks } = markedIn(it, wanted);
  let [all, from] = ["", 0];
  for (const { start, end } of marks) {
    all += `${text.slice(from, start)}[${text.slice(start, end)}]`;
    from = end;
  }
  return all + text.slice(from);
}

test("a line shows the text and a little of what is before it", () => {
  const at = (text: string) => line("a", 1, text);
  expect(drawn(at("\t\tlet fee = FEE;"), "fee")).toBe("let [fee] = [FEE];");
  expect(drawn(at("a.b*c"), "B*")).toBe("a.[b*]c");
  const far = "export const theFirstThing = another(thing, fee, 2)";
  expect(drawn(at(far), "fee")).toBe("\u{2026}= another(thing, [fee], 2)");
  const long = `${"x".repeat(80)}fee`;
  expect(drawn(at(long), "fee")).toBe(`\u{2026}${"x".repeat(24)}[fee]`);
  // What the engine has cut away is said as well.
  const cut = { ...at("  a fee b"), cut_before: true, cut_after: true };
  expect(drawn(cut, "fee")).toBe("\u{2026}  a [fee] b\u{2026}");
  // With letters that get longer when they are small, no other ones are marked.
  expect(drawn(at("\u{130}\u{130} fee"), "fee")).toBe("\u{130}\u{130} fee");
});

test("what is selected is looked for when it is one thing", () => {
  expect(pickedText(" nextAttempt ")).toBe("nextAttempt");
  for (const it of [undefined, "", "  ", "a\nb", "x".repeat(201)])
    expect(pickedText(it)).toBeUndefined();
});

test("it says how much that is, and what is missing", () => {
  const lines = [line("a", 1, "x"), line("a", 2, "x"), line("b", 1, "x")];
  expect(foundIn(found(lines))).toBe("3 lines in 2 files");
  expect(foundIn(found(lines.slice(2)))).toBe("1 line in 1 file");
  expect(foundIn(found([]))).toBe("");
  expect(foundIn(found(lines, { end: "more_lines" }))).toBe(
    "The first 3 lines, in 2 files. More text finds fewer.",
  );
  const many = { end: "not_all_files", files: 4_000 } as const;
  expect(foundIn(found([], many))).toMatch(/^Only 4,000 files were looked/);
  expect(foundIn(found(lines, many))).toMatch(
    /^3 lines in 2 files\. Only 4,000/,
  );
  expect(notSearched(0)).toBeUndefined();
  expect(notSearched(1)).toMatch(/^1 file or folder wasn't searched\. It may/);
  expect(notSearched(2)).toMatch(/^2 files or folders weren't searched\. They/);
});

test("what was found is forgotten when a project ends, and not what is on screen", () => {
  const [shown, other] = [finderOf("shown"), finderOf("other")];
  const leave = shown.watch(() => {});
  hear({ push: "event", kind: "project.renamed" });
  expect(finderOf("other")).toBe(other);
  hear({ push: "event", kind: "project.closed" });
  expect(finderOf("other")).not.toBe(other);
  expect(finderOf("shown")).toBe(shown);
  leave();
  hear({ push: "event", kind: "project.purged" });
  expect(finderOf("shown")).not.toBe(shown);
});
