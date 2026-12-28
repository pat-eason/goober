// What somebody sees of a file that they have found by its name.

import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, expect, test, vi } from "vitest";

let answer: object;
vi.stubGlobal("window", {
  goober: {
    onStatus() {},
    subscribe() {},
    invoke: async () => ({ result: answer }),
  },
});
const { Lines } = await import("./beginning.tsx");
const { whole } = await import("./data/content.ts");

const words = async (path = "src/pay.ts") => {
  const read = whole({ ref: "", folder: "shop", path });
  const html = renderToStaticMarkup(
    <Lines content={await read()} path={path} />,
  );
  return html.replaceAll(/<[^>]+>/g, "");
};
const text = (text: string, more = {}) => ({
  state: "ok",
  size: text.length,
  secrets_hint: false,
  text: {
    text,
    lines: text.split("\n").length - 1,
    truncated: false,
    long_lines: [],
  },
  ...more,
});

beforeEach(() => {
  answer = text("");
});

test("it begins with its first lines, and says how many more there are", async () => {
  answer = text("const fee = 3;\n\nexport { fee };\n");
  expect(await words()).toBe("1const fee = 3;23export { fee };");
  const many = Array.from({ length: 1_281 }, (_, at) => `line ${at + 1}\n`);
  answer = text(many.join(""));
  const said = await words();
  expect(said).toContain("80line 80");
  expect(said).not.toContain("line 81");
  expect(said).toMatch(/And 1,201 more lines$/);
});

test("what cannot be shown says why, and secrets stay where they are", async () => {
  expect(await words()).toBe("This file is empty.");
  answer = text("TOKEN=canary\n", { secrets_hint: true });
  expect(await words(".env")).toMatch(/^This file may contain secrets\./);
  expect(await words(".env")).not.toContain("canary");
  answer = { state: "binary", size: 9, secrets_hint: false, text: null };
  expect(await words("logo.png")).toMatch(/^This isn(&#x27;|')t text\./);
});

test("it is text: no markup, and what hides is written out", async () => {
  answer = text("<b>bold</b> \u202egnp.exe\n");
  const said = await words("notes.txt");
  expect(said).toContain("&lt;b&gt;bold&lt;/b&gt;");
  expect(said).toContain("U+202E");
  expect(said).not.toContain("\u202e");
});
