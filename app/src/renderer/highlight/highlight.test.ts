import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { expect, test } from "vitest";
import {
  highlight,
  highlightRows,
  type Language,
  LONGEST_TEXT,
  languageOf,
  languageOfFile,
  pieces,
  type Span,
} from "./highlight.ts";
import { Painter } from "./painter.ts";
import { KINDS, LONGEST_LINE, scan } from "./scan.ts";

const here = new URL("samples/", import.meta.url);

/** `⟦keyword const⟧ a = ⟦number 1⟧`, over several lines one for each. */
const marked = (text: string, spans: readonly Span[]): string =>
  pieces(text, spans)
    .map(({ text, kind }) =>
      kind === undefined ? text : `\u27e6${kind} ${text}\u27e7`,
    )
    .join("");

const plain = (marked: string): string =>
  marked.replace(/\u27e6[a-z]+ /g, "").replaceAll("\u27e7", "");

const named = (name: string): Language => {
  const it = languageOf(name);
  if (!it) throw new Error(name);
  return it;
};

const NAMES = [
  ...["c", "css", "diff", "go", "html", "java", "javascript", "json", "python"],
  ...["ruby", "rust", "shell", "sql", "toml", "tsx", "typescript", "yaml"],
];

test("there is a sample of each language", () => {
  expect(readdirSync(here).sort()).toEqual(NAMES.map((each) => `${each}.txt`));
});

// Each file has the code with its marks. After a change on purpose:
// UPDATE_SAMPLES=1 pnpm exec vitest run src/renderer/highlight
test.each(NAMES)("a sample of %s", (name) => {
  const file = new URL(`${name}.txt`, here);
  const sample = readFileSync(file, "utf8");
  const text = plain(sample);
  const found = marked(text, highlight(text, named(name)));
  if (process.env.UPDATE_SAMPLES) writeFileSync(file, found);
  else expect(found).toBe(sample);
});

test("a language is only ever found by its name in the list", () => {
  expect(languageOf('ts title="pay.ts"')).toBe(named("typescript"));
  expect(languageOf("C++")).toBe(named("c"));
  expect(languageOf("{.rust}")).toBeUndefined();
  for (const none of ["", "text", "constructor", "__proto__", "mermaid"])
    expect(languageOf(none)).toBeUndefined();
  expect(languageOfFile("src/a.test.TSX")).toBe(named("tsx"));
  expect(languageOfFile("Cargo.lock")).toBeUndefined();
  for (const none of ["Makefile", "ts", ".ts/a", "a.constructor", "a."])
    expect(languageOfFile(none)).toBeUndefined();
});

test("a long text and a long line have no colours, and what is after it does", () => {
  const ts = named("ts");
  const line = `const a = "${"x".repeat(LONGEST_LINE)}";`;
  expect(marked(`${line}\nconst b;`, highlight(`${line}\nconst b;`, ts))).toBe(
    `${line}\n\u27e6keyword const\u27e7 b;`,
  );
  const whole = "const a;\n".repeat(LONGEST_TEXT / 9);
  expect(highlight(whole, ts)).not.toEqual([]);
  expect(highlight(whole + "a".repeat(10), ts)).toEqual([]);
});

/** Always the same ones. */
function* chance(seed: number): Generator<number, never> {
  for (let it = seed; ; ) {
    it = (Math.imul(it, 1_103_515_245) + 12_345) >>> 0;
    yield it / 2 ** 32;
  }
}

/** What begins or ends something in one of the languages. */
const BITS = [
  ..."\"'`/\\<>{}[]()$#@!:=-+*.,;&|%_ \t\r",
  ..."aZ019\u00e9\u202e\u{1f600}",
  ...["/*", "*/", "//", "<!--", "-->", '"""', "'''", "${", "#{", "$(", "</"],
  ...["<a", "/>", "=>", 'r#"', "'\\", "<<E", "<<'E'", "const ", "return "],
  ...[
    "in ",
    "case ",
    "#include ",
    "0x",
    "1e-",
    "class ",
    ": |",
    "- ",
    "@media",
  ],
];

test("whatever comes: every character stays, once, and it takes few steps", () => {
  const next = chance(116);
  for (const name of NAMES) {
    const language = named(name);
    for (let times = 0; times < 300; times++) {
      let text = "";
      while (text.length < 200)
        text += BITS[Math.floor(next.next().value * BITS.length)];
      const all = text.repeat(1 + (times % 8));
      let open: Parameters<typeof scan>[2];
      // The second time it begins in whatever the first one has left open.
      for (let line = 0; line < 2; line++) {
        const found = scan(all, language, open);
        let at = 0;
        for (const { start, end, kind } of found.spans) {
          expect(start).toBeGreaterThanOrEqual(at);
          expect(end).toBeGreaterThan(start);
          expect(KINDS).toContain(kind);
          at = end;
        }
        expect(at).toBeLessThanOrEqual(all.length);
        expect(found.steps, `${name}: ${text}`).toBeLessThanOrEqual(
          4 * all.length + 64,
        );
        open = found.open;
      }
      expect(plain(marked(text, highlight(text, language)))).toBe(
        plain(marked(text, [])),
      );
    }
  }
  // The steps say whether it is fast. A busy Mac only needs longer for so many.
}, 60_000);

test("twice as much takes twice as many steps, also of the worst", () => {
  const worst = [
    ...BITS,
    "a b ",
    '"a" ',
    "${ ",
    "'\\ ",
    "< ",
    "/ = ",
    "((",
    "a=",
  ];
  for (const name of NAMES)
    for (const bit of worst) {
      const steps = (length: number) =>
        scan(bit.repeat(length / bit.length), named(name), undefined).steps;
      expect(steps(1_600), `${name}: ${bit}`).toBeLessThanOrEqual(
        2.1 * steps(800) + 8,
      );
    }
});

test("no pattern in here can take long", () => {
  for (const file of readdirSync(new URL(".", import.meta.url))) {
    if (!file.endsWith(".ts") || file.endsWith(".test.ts")) continue;
    const source = readFileSync(new URL(file, import.meta.url), "utf8")
      .split("\n")
      .filter((line) => !/^\s*(\/\/|\*|\/\*)/.test(line))
      .join("\n");
    const patterns = [
      ...source.matchAll(/[(=,?:!\s](\/(?![/*\s])[^\n]+?\/[a-z]*)[,.);\s]/g),
    ];
    if (file !== "painter.ts" && file !== "highlight.ts")
      expect(patterns.length, file).toBeGreaterThan(3);
    for (const [, pattern = ""] of patterns) {
      expect(pattern, file).not.toMatch(/\([^)]*[*+}][^)]*\)[*+{]/);
      expect(pattern, file).not.toMatch(/\\[1-9]/);
    }
    expect(source, file).not.toContain("RegExp");
  }
});

const row = (kind: "line" | "added" | "removed" | "part", text: string) => ({
  kind,
  text,
});
const drawn = (...rows: ReturnType<typeof row>[]) => {
  const spans = highlightRows(rows, named("ts"));
  return rows.map(({ text }, at) => marked(text, spans[at] ?? []));
};

test("in a change the text before and the text now are two texts", () => {
  expect(
    drawn(
      row("part", "function pay()"),
      row("line", "a = 1;"),
      row("removed", "/* it"),
      row("removed", "ends */"),
      row("added", "let b;"),
      row("line", "let c;"),
    ),
  ).toEqual([
    "function pay()",
    "a = \u27e6number 1\u27e7;",
    "\u27e6comment /* it\u27e7",
    "\u27e6comment ends */\u27e7",
    "\u27e6keyword let\u27e7 b;",
    "\u27e6keyword let\u27e7 c;",
  ]);
});

test("a part of a change can begin in the middle of a comment", () => {
  expect(
    drawn(
      row("part", ""),
      row("line", " * if it's paid"),
      row("line", " */"),
      row("added", "let b;"),
      row("part", ""),
      row("line", "let c;"),
    ),
  ).toEqual([
    "",
    "\u27e6comment  * if it's paid\u27e7",
    "\u27e6comment  */\u27e7",
    "\u27e6keyword let\u27e7 b;",
    "",
    "\u27e6keyword let\u27e7 c;",
  ]);
});

test("code that grows is only looked at where it grows", () => {
  const painter = new Painter();
  const ts = named("ts");
  const first = "let a; /* one\n";
  const before = painter.paint([first, "two"], ts);
  const after = painter.paint([first, "two */ let b"], ts);
  expect(after[0]).toBe(before[0]);
  expect(marked("two */ let b", after[1] ?? [])).toBe(
    "\u27e6comment two */\u27e7 \u27e6keyword let\u27e7 b",
  );
  // It is the same as if all of it had come at once.
  expect(marked(first, after[0] ?? [])).toBe(
    marked(first, highlight(first, ts)),
  );
  expect(painter.paint(["let a;"], ts)).toHaveLength(1);
  expect(painter.paint(["let a;"], undefined)).toEqual([]);
  expect(painter.paint(["let a;", "x".repeat(LONGEST_TEXT)], ts)).toEqual([]);
});

test("hidden_characters: they are named, and the colours stay where they are", () => {
  const text = 'let a = "\u202e\u{1f600}"; // \u200b';
  expect(pieces(text, highlight(text, named("ts")))).toEqual([
    { text: "let", kind: "keyword", isHidden: false },
    { text: " a = ", kind: undefined, isHidden: false },
    { text: '"', kind: "string", isHidden: false },
    { text: "U+202E", kind: undefined, isHidden: true },
    { text: '\u{1f600}"', kind: "string", isHidden: false },
    { text: "; ", kind: undefined, isHidden: false },
    { text: "// ", kind: "comment", isHidden: false },
    { text: "U+200B", kind: undefined, isHidden: true },
  ]);
});
