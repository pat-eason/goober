import { expect, test } from "vitest";
import { hasTooManyWords, lineIn, Searchable, typedWords } from "./words.ts";

/** With brackets around what is marked. */
function marked(text: string, typed: string): string {
  const { marks } = new Searchable(text).marked(typedWords(typed));
  let [shown, place] = ["", 0];
  for (const { start, end } of marks) {
    expect(start).toBeGreaterThanOrEqual(place);
    shown += `${text.slice(place, start)}[${text.slice(start, end)}]`;
    place = end;
  }
  return shown + text.slice(place);
}

test("a word is found by how it begins, whatever its case and accents", () => {
  const text = new Searchable("Payment step, für Émile");
  for (const typed of ["pay", "STEP", "fur", "emile", "step pay", "É"])
    expect(text.hasAll(typedWords(typed)), typed).toBe(true);
  for (const typed of ["ment", "pay now", "", "-", "🚀"])
    expect(text.hasAll(typedWords(typed)), typed).toBe(false);
});

test("it is these words and nothing else, whatever is between them", () => {
  const text = new Searchable("Dark mode");
  expect(text.is(typedWords("dark-MODE "))).toBe(true);
  expect(text.is(typedWords("dark mod"))).toBe(false);
  expect(text.is(typedWords("dark"))).toBe(false);
  expect(text.is([])).toBe(false);
  expect(new Searchable("").is([])).toBe(false);
});

test("somebody is on the way to a name from its first letter to its last", () => {
  const text = new Searchable("New project");
  for (const typed of ["n", "new", "new p", "NEW-project"])
    expect(text.begins(typedWords(typed)), typed).toBe(true);
  for (const typed of ["", "pro", "ne project", "new project now"])
    expect(text.begins(typedWords(typed)), typed).toBe(false);
});

test("the marks go around the letters that were typed", () => {
  expect(marked("Payment step", "pay st")).toBe("[Pay]ment [st]ep");
  expect(marked("Payment step", "p payment")).toBe("[Payment] step");
  expect(marked("Back to the standard look", "look")).toBe(
    "Back to the standard [look]",
  );
  expect(marked("Nothing here", "x")).toBe("Nothing here");
  // Whole characters: an accent stays with its letter, in either way to write it.
  expect(marked("Émile", "e")).toBe("[É]mile");
  expect(marked("E\u0301mile", "em")).toBe("[E\u0301m]ile");
  // One letter can become two.
  expect(marked("İzmir", "iz")).toBe("[İz]mir");
});

test("what is written without spaces is found wherever it is", () => {
  expect(marked("設定画面を直す", "画面")).toBe("設定[画面]を直す");
  expect(new Searchable("設定画面").hasAll(typedWords("面"))).toBe(true);
  expect(new Searchable("payment").hasAll(typedWords("ment"))).toBe(false);
});

test("one slip in a long word is seen, and what was meant is known", () => {
  const text = new Searchable("New Session");
  const meant = {
    // Missing, too many, wrong, changed places, and on the way to it.
    sesion: "session",
    sesssion: "session",
    sezsion: "session",
    sessoin: "session",
    zession: "session",
    sesio: "sessio",
    sessions: "session",
  };
  for (const [typed, word] of Object.entries(meant))
    expect(text.meantBy(typed), typed).toBe(word);
  // Two slips, two short words, and another word.
  for (const typed of ["sezzoin", "nwe", "sesi", "mission"])
    expect(text.meantBy(typed), typed).toBeUndefined();
});

test("no more is looked for than the engine looks for", () => {
  const nine = "a b c d e f g h i";
  expect(typedWords(nine)).toEqual([..."abcdefgh"]);
  expect(hasTooManyWords(nine)).toBe(true);
  expect(hasTooManyWords("a b c d e f g h")).toBe(false);
  const long = `${"x".repeat(255)} late`;
  expect(typedWords(long)).toEqual(["x".repeat(255)]);
  expect(hasTooManyWords(long)).toBe(true);
});

test("the number of a line behind a file is no word to look for", () => {
  expect(lineIn("src/pay.ts:12")).toEqual({ text: "src/pay.ts", line: 12 });
  expect(lineIn(" pay.ts:12:5: ")).toEqual({ text: "pay.ts", line: 12 });
  for (const text of [
    "at 12:30",
    "12:30",
    "1.2:3",
    "TODO:12",
    "pay.ts",
    "a.b:",
  ])
    expect(lineIn(text)).toEqual({ text });
});
