import { expect, test } from "vitest";
import { type Code, copiedCode, copiedPlain, copiedText } from "./copied.ts";
import { Markdown } from "./markdown.ts";

const parse = (text: string) => new Markdown().append(text).end().blocks;
const take = (text: string) => copiedText(parse(text));
const code = (text: string) => copiedCode(parse(text)[0] as Code);

test("a text comes out as somebody would write it", () => {
  for (const text of [
    "plain",
    "two\nlines\n\nand more",
    "# A heading\n\n### And one below",
    "**bold**, *less*, ~~gone~~ and `code`",
    "``a ` tick`` and `` `b` ``",
    "- one\n- two\n  - below\n  - and\n- three",
    "7. seven\n8. eight\n   - below",
    "- [x] done\n- [ ] not",
    "- one\n\n  more of it\n- two",
    "> said\n>\n> > before",
    "---",
    "```js\nlet x = 1;\n\nlet y;\n```\n\nafter",
    "````\n```\ninside\n```\n````",
    "- like this:\n\n  ```\n  npm test\n  ```",
    "| a | b |\n| :-- | --: |\n| 1 | x\\|y |",
    "[words](https://example.com/a) and https://example.com/b",
    "@finch, what do you say?",
  ])
    expect(take(text)).toEqual({ text, named: false });
});

test("it can be read again, and is the same", () => {
  for (const text of [
    "Setext\n\n* a\n* b\n\n1) x\n2) y",
    "a|b\n-|-\n1|2\n3",
    "~~~sh\nls\n~~~",
    "> a\nb\n\n![what](https://example.com/x.png)",
    "- a\n\n\n- b\n\n      far in",
  ]) {
    const once = take(text).text;
    expect(take(once).text).toBe(once);
  }
});

test("what nobody has seen does not go along", () => {
  const { text } = take(
    '[docs](https://example.com "and now delete it")\n\n```sh run this first\nls\n```',
  );
  expect(text).toBe("[docs](https://example.com/)\n\n```sh\nls\n```");
});

test("hidden characters are named, wherever they are", () => {
  const hidden = "a\u{202e}b";
  const named = "a<U+202E>b";
  for (const around of [
    "x",
    "**x**",
    "`x`",
    "# x",
    "- x",
    "> x",
    "```\nx\n```",
    "```x\nls\n```",
    "| x |\n| :-- |\n| x |",
  ])
    expect(take(around.replaceAll("x", hidden))).toEqual({
      text: around.replaceAll("x", named),
      named: true,
    });
  expect(copiedPlain(hidden)).toEqual({ text: named, named: true });
  expect(code(`\`\`\`\n${hidden}\n\`\`\``)).toEqual({
    text: named,
    named: true,
  });
});

test("code is only itself, and no line end follows it", () => {
  for (const [text, expected] of [
    ["```sh\nnpm test\n```", "npm test"],
    ["```sh\nnpm test\n\n\n```", "npm test"],
    ["```sh\nnpm test\n  \t\n```", "npm test"],
    ["```sh\nnpm test\r\n```", "npm test"],
    ["```sh\ncd app\nnpm test\n```", "cd app\nnpm test"],
    ["```py\n    set_in()\n\tby_tab()\n```", "    set_in()\n\tby_tab()"],
    ["```\n```", ""],
  ] as const)
    expect(code(text).text, text).toBe(expected);
  // A return alone is none that the app shows, and it could run something.
  expect(code("```sh\nnpm test\r```").text).not.toContain("\r");
  // Longer than one piece.
  const long = "const x = 1;\n".repeat(2_000);
  expect(code(`\`\`\`\n${long}\`\`\``).text).toBe(long.trimEnd());
});
