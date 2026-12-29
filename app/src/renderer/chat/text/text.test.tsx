import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { Markdown } from "./markdown.ts";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { Text } = await import("./text.tsx");

const drawn = (text: string): string =>
  renderToStaticMarkup(
    <Text blocks={new Markdown().append(text).end().blocks} />,
  );

const fence = (language: string, ...lines: string[]): string =>
  ["```".concat(language), ...lines, "```", ""].join("\n");

test("code has colours when its language is known, and none otherwise", () => {
  expect(drawn(fence("ts", "const a = 1;"))).toContain(
    '<code><span class="code-keyword">const</span> a = <span class="code-number">1</span>;\n</code>',
  );
  expect(drawn(fence("", "const a = 1;"))).toContain(
    "<code>const a = 1;\n</code>",
  );
  expect(drawn(fence("constructor", "const a = 1;"))).toContain(
    "<code>const a = 1;\n</code>",
  );
});

test("code is text, whatever is in it and whatever its language is called", () => {
  const bad = '<img src=x onerror="alert(1)"></code><script>alert(1)</script>';
  for (const name of ["html", "tsx", "js", "css", "sh", "yaml", "", bad]) {
    const page = drawn(fence(name, bad, `const a = "${bad}";`));
    expect(page, name).not.toMatch(/<(img|script)/);
    // No class comes from what was written.
    for (const [, all = ""] of page.matchAll(/class="([^"]*)"/g))
      expect(all).toMatch(/^[a-z -]+$/);
  }
});

test("a word at the beginning is shown in another way, and all else stays", () => {
  const first = { word: "/plan", shown: <b>chip</b> };
  const withFirst = (text: string) =>
    renderToStaticMarkup(
      <Text blocks={new Markdown().append(text).end().blocks} first={first} />,
    );
  expect(withFirst("/plan the *garden*\n\n- beans")).toMatch(
    /^<div class="text"><p dir="auto"><b>chip<\/b> the <em>garden<\/em><\/p><ul>/,
  );
  expect(withFirst("/plan")).toBe(
    '<div class="text"><p dir="auto"><b>chip</b></p></div>',
  );
  // Where the text turned out to begin with something else, nothing is lost.
  expect(withFirst("> /plan")).toMatch(/<b>chip<\/b><\/p><blockquote>.*\/plan/);
});

test("hidden_characters: in code with colours they are named as well", () => {
  const page = drawn(fence("ts", 'const a = "\u202eb";'));
  expect(page).not.toContain("\u202e");
  expect(page).toMatch(/class="hidden-character"[^>]*>U\+202E</);
});
