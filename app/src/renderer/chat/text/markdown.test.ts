import { expect, test, vi } from "vitest";
import { parts, unhidden } from "./hidden.ts";
import { type Inline, inline, textOf } from "./inline.ts";
import { type Block, LONGEST, Markdown } from "./markdown.ts";

// Only ends a test that has failed. Nothing here measures speed.
vi.setConfig({ testTimeout: 120_000 });

const parse = (text: string) => new Markdown().append(text).end().blocks;

/** A tree in one line, to compare by eye. */
const draw = (inside: readonly Inline[]): string =>
  inside
    .map((each) => {
      if (typeof each === "string") return each;
      if (each.kind === "break") return "/";
      if (each.kind === "code") return `code(${each.text})`;
      if (each.kind === "mention") return `@(${each.name})`;
      if (each.kind === "link" || each.kind === "picture")
        return `${each.kind}(${draw(each.inside)}|${each.href ?? `no ${each.address}`})`;
      return `${each.kind}(${draw(each.inside)})`;
    })
    .join("");

const drawBlocks = (blocks: readonly Block[]): string =>
  blocks
    .map((block) => {
      switch (block.kind) {
        case "paragraph":
          return `p(${draw(block.inside)})`;
        case "heading":
          return `h${block.level}(${draw(block.inside)})`;
        case "rule":
          return "rule";
        case "code":
          return `code:${block.language}(${block.pieces.join("")})`;
        case "quote":
          return `quote(${drawBlocks(block.inside)})`;
        case "list": {
          const items = block.items.map(({ ticked, inside }) => {
            const box = ticked === undefined ? "" : ticked ? "[x]" : "[ ]";
            return `${box}${drawBlocks(inside)}`;
          });
          return `list${block.start ?? ""}(${items.join("; ")})`;
        }
        case "table": {
          const row = (cells: readonly (readonly Inline[])[]) =>
            cells.map(draw).join("|");
          const all = [block.head, ...block.rows].map(row);
          return `table[${block.align.map((each) => each ?? "-")}](${all.join(" / ")})`;
        }
        default:
          return block satisfies never;
      }
    })
    .join(" ");

test("within a line", () => {
  for (const [text, expected] of [
    ["plain", "plain"],
    ["*a* **b** _c_ __d__ ~~e~~", "em(a) strong(b) em(c) strong(d) del(e)"],
    ["***both***", "em(strong(both))"],
    ["**a *b* c**", "strong(a em(b) c)"],
    ["2 * 3 * 4, snake_case_name, ~5", "2 * 3 * 4, snake_case_name, ~5"],
    ["**open and *closed*", "**open and em(closed)"],
    ["*a **b* c**", "em(a em(em(b) c))"],
    ["`*a*` and ``b ` c``", "code(*a*) and code(b ` c)"],
    ["` `` `", "code(``)"],
    ["a ` b", "a ` b"],
    ["\\*not\\* \\a \\\\", "*not* \\a \\"],
    ["&lt;b&gt; &amp;amp; &copy;", "<b> &amp; &copy;"],
    ["one\ntwo\\\nthree", "one/two/three"],
    ["ask @kim, @kim-2. a@b.c @x/y", "ask @(kim), @(kim-2). a@b.c @x/y"],
    [
      "[a **b**](https://example.com/x)",
      "link(a strong(b)|https://example.com/x)",
    ],
    [
      '[a](https://example.com "seen by nobody")',
      "link(a|https://example.com/)",
    ],
    ["[a](<https://example.com/a b>)", "link(a|https://example.com/a%20b)"],
    ["[a](https://example.com/(x))", "link(a|https://example.com/(x))"],
    ["[a] (b) [c][d] [e]", "[a] (b) [c][d] [e]"],
    [
      "[a [b](https://b.example) c](https://a.example)",
      "[a link(b|https://b.example/) c](link(|https://a.example/))",
    ],
    [
      "![alt *x*](https://example.com/a.png)",
      "picture(alt x|https://example.com/a.png)",
    ],
    ["<https://example.com> <b>", "link(|https://example.com/) <b>"],
    [
      "see https://example.com/a_b_c. (https://example.com/x)",
      "see link(|https://example.com/a_b_c). (link(|https://example.com/x))",
    ],
    ["xhttps://example.com", "xhttps://example.com"],
    ["[a](javascript:alert(1))", "link(a|no javascript:alert(1))"],
    [
      "[https://bank.example](https://evil.example)",
      "link(https://bank.example|https://evil.example/)",
    ],
    [
      "[**https://bank.example** and <https://b.example>](https://evil.example)",
      "link(strong(https://bank.example) and https://b.example|https://evil.example/)",
    ],
    ["[https://example.com/a] b", "[link(|https://example.com/a)] b"],
    ["[a](http://example.com)", "link(a|no http://example.com)"],
    ["[a](https://x:y@example.com)", "link(a|no https://x:y@example.com)"],
    ["[a](/agents)", "link(a|no /agents)"],
  ] as const)
    expect(draw(inline(text)), text).toBe(expected);
});

test("blocks", () => {
  for (const [text, expected] of [
    ["a\nb\n\nc", "p(a/b) p(c)"],
    [
      "# One\n###### Six ##\n#no\n####### no",
      "h1(One) h6(Six) p(#no/####### no)",
    ],
    ["a\n# b\n---\nc", "p(a) h1(b) rule p(c)"],
    ["- a\n- b\n\n  more\n- c", "list(p(a); p(b) p(more); p(c))"],
    [
      "1. a\n2. b\n   - c\n     - d\n3) e",
      "list1(p(a); p(b) list(p(c) list(p(d)))) list3(p(e))",
    ],
    ["7. a", "list7(p(a))"],
    ["- [ ] a\n- [x] b", "list([ ]p(a); [x]p(b))"],
    ["- a\nlazy\n\nafter", "list(p(a/lazy)) p(after)"],
    ["- a\n* b", "list(p(a)) list(p(b))"],
    ["the year\n2020. was odd", "p(the year/2020. was odd)"],
    ["> a\n> > b\n> - c\n\nd", "quote(p(a) quote(p(b)) list(p(c))) p(d)"],
    ["```js\na *b*\n\n  c\n```\nd", "code:js(a *b*\n\n  c\n) p(d)"],
    ["~~~\n```\n~~~", "code:(```\n)"],
    ["```\nopen", "code:(open)"],
    ["```\nopen\n``", "code:(open\n``)"],
    ["- a\n  ```\n  b\n  ```\n- c", "list(p(a) code:(b\n); p(c))"],
    ["```a``` b", "p(code(a) b)"],
    [
      "|a|b|\n|-|:-:|\n|1|`2`|\n|3|\n|4|5|6|",
      "table[-,center](a|b / 1|code(2) / 3| / 4|5 | 6)",
    ],
    [
      "Text\na | b\n--: | :--\nc \\| d | e\n\nf",
      "p(Text) table[end,start](a|b / c | d|e) p(f)",
    ],
    ["a | b\nc", "p(a | b/c)"],
    [
      "<script>alert(1)</script>\n<b>x</b>",
      "p(<script>alert(1)</script>/<b>x</b>)",
    ],
    ["a\r\nb\r\n\r\nc", "p(a/b) p(c)"],
    ["", ""],
    ["\n\n", ""],
  ] as const)
    expect(drawBlocks(parse(text)), JSON.stringify(text)).toBe(expected);
});

/** The same numbers each time, so that a failure can be looked at again. */
function dice(seed: number) {
  let state = seed;
  return (sides: number): number => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return (state >>> 16) % sides;
  };
}

const SCRAPS =
  "a b cd ef\n \n\n # ## * ** _ __ ~~ ` ``` ~~~ > - + 1. 2) [ ] ( ) ![ ]( | |- --- [x] \\ @ @kim < > & &amp; https://example.com/q :".split(
    / /,
  );

function scribble(roll: (sides: number) => number, most: number): string {
  let text = "";
  for (let i = roll(most); i >= 0; i--)
    text += `${SCRAPS[roll(SCRAPS.length)]}${[" ", "", "\n", ""][roll(4)]}`;
  return text;
}

test("in any pieces it comes out the same, and what is done stays the same object", () => {
  for (let seed = 0; seed < 1_500; seed++) {
    const roll = dice(seed);
    const text = scribble(roll, 60);
    const growing = new Markdown();
    let before: readonly Block[] = [];
    for (let at = 0; at < text.length; ) {
      const length = 1 + roll(9);
      growing.append(text.slice(at, at + length));
      at += length;
      const kept = growing.blocks.filter((block) => before.includes(block));
      // At most the last block is another one.
      expect(kept.length).toBeGreaterThanOrEqual(before.length - 2);
      before = growing.blocks;
    }
    growing.end();
    expect(drawBlocks(growing.blocks), JSON.stringify(text)).toBe(
      drawBlocks(parse(text)),
    );
  }
});

test("no text is left out", () => {
  const letters = (text: string) =>
    text.replaceAll("&amp;", "&").match(/[a-z]/g)?.sort().join("");
  const all = (blocks: readonly Block[]): string =>
    blocks
      .map((block) => {
        if (block.kind === "rule") return "";
        if (block.kind === "code")
          return block.language + block.pieces.join("");
        if (block.kind === "quote") return all(block.inside);
        if (block.kind === "list")
          return block.items
            .map(({ ticked, inside }) => (ticked ? "x" : "") + all(inside))
            .join("");
        if (block.kind === "table")
          return [block.head, ...block.rows].flat().map(written).join("");
        return written(block.inside);
      })
      .join("");
  const written = (inside: readonly Inline[]): string =>
    inside
      .map((each) => {
        if (typeof each === "string" || !("inside" in each))
          return textOf([each]);
        const address = "address" in each ? each.address : "";
        return written(each.inside) + address;
      })
      .join("");
  for (let seed = 0; seed < 3_000; seed++) {
    const text = scribble(dice(seed), 50);
    // The rest of the line after the name of a language is nowhere shown.
    if (/(```|~~~)[^\n]*\S\s+\S/.test(text)) continue;
    expect(letters(all(parse(text))), JSON.stringify(text)).toBe(letters(text));
  }
});

test("markdown_work: each piece is looked at a few times, however long the text is", () => {
  const texts = {
    paragraphs: "Some words that make a line.\n\n",
    "one paragraph": "word ",
    "one line": "x",
    list: "- an entry\n",
    table: "| a | b |\n",
    "nested list": "- a\n  - b\n    - c\n",
  };
  for (const [name, each] of Object.entries(texts)) {
    const text = each.repeat(Math.ceil(200_000 / each.length));
    const growing = new Markdown();
    const size = 200;
    let pieces = 0;
    for (let at = 0; at < text.length; at += size, pieces++)
      growing.append(text.slice(at, at + size));
    // For each piece no more than the block that is open, a few times over.
    expect(growing.read / pieces, name).toBeLessThan(3 * LONGEST);
    const whole = new Markdown().append(text);
    expect(whole.read / text.length, name).toBeLessThan(8);
  }
  // Code is never read again at all.
  const code = new Markdown().append("```\n");
  for (let i = 0; i < 5_000; i++) code.append("a line of code\n");
  expect(code.read).toBe(5_000 * "a line of code\n".length);
  const [block] = code.blocks;
  expect(block?.kind === "code" && block.pieces.length).toBeGreaterThan(10);
});

test("a text that was made to keep the page busy does not", () => {
  // Each would take minutes if the work grew with the square of the length.
  // Without a limit of its own this only fails by never ending.
  const length = 200_000;
  for (const each of [
    "*",
    "*a ",
    "*a **b ",
    "_a*",
    "`",
    "`` ` ",
    "[",
    "[a](",
    "[a](b",
    "![",
    "](",
    "<a:",
    "@",
    "@a",
    "&",
    "~~a",
    "> ",
    "- ",
    "- a\n ",
    "\n ",
    "#",
    "# ",
    "* * ",
    "|",
    "|-",
    "a|b\n-|",
    "https://",
    "(https://a.b",
    "\\",
    "1. ",
    "```\n~~~\n",
    "\u{202e}",
    "a\u{200d}",
  ]) {
    const text = each.repeat(Math.ceil(length / each.length));
    for (const start of ["", "- a\n\n", "a", "```\n"])
      expect(() => parse(start + text)).not.toThrow();
    parts(text);
  }
});

test("nothing is nested deeper than it can be drawn", () => {
  const deepest = (inside: readonly Inline[]): number =>
    Math.max(
      0,
      ...inside.map((each) =>
        typeof each !== "string" && "inside" in each
          ? 1 + deepest(each.inside)
          : 0,
      ),
    );
  const text = "*a _b ".repeat(400) + "c_ c* ".repeat(400);
  expect(deepest(inline(text))).toBeLessThan(20);
  expect(
    deepest(inline(`${"*_".repeat(500)}a${"_*".repeat(500)}`)),
  ).toBeLessThan(20);
  const blocks = (all: readonly Block[]): number =>
    Math.max(
      0,
      ...all.map((block) => {
        if (block.kind === "quote") return 1 + blocks(block.inside);
        if (block.kind === "list")
          return (
            1 + Math.max(...block.items.map((item) => blocks(item.inside)))
          );
        return 0;
      }),
    );
  expect(blocks(parse("> ".repeat(500)))).toBeLessThan(10);
  expect(blocks(parse("- ".repeat(500)))).toBeLessThan(10);
});

test("hidden characters are shown as what they are", () => {
  for (const [text, expected] of [
    ["abc", "abc"],
    ["a\u{202e}b", "a[U+202E]b"],
    ["a\u{200b}b\u{feff}", "a[U+200B]b[U+FEFF]"],
    ["\u{2066}x\u{2069}", "[U+2066]x[U+2069]"],
    ["\u{e0041}\u{e0042}", "[U+E0041][U+E0042]"],
    ["a\u{3164}b\u{2800}", "a[U+3164]b[U+2800]"],
    ["a\u{1b}[31m\u{0}", "a[U+001B][31m[U+0000]"],
    ["\u{d800}", "[U+D800]"],
    ["a\tb\nc", "a\tb\nc"],
    // What belongs to how something is written stays.
    ["\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}", undefined],
    ["\u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}", undefined],
    ["\u{2764}\u{fe0f}\u{200d}\u{1f525}", undefined],
    ["1\u{fe0f}\u{20e3}", undefined],
    ["\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}", undefined],
    ["\u{915}\u{94d}\u{200d}\u{937}", undefined],
    // And the same characters where they belong to nothing.
    ["a\u{200d}b", "a[U+200D]b"],
    ["\u{200d}a", "[U+200D]a"],
    ["\u{1f468}\u{200d}a", "\u{1f468}[U+200D]a"],
    ["a\u{fe0f}", "a[U+FE0F]"],
  ] as const)
    expect(unhidden(text)).toBe(expected ?? text);
});
