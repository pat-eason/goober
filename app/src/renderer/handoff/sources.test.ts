// What must stay out of the screens of a handoff, read from the code itself.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const APP = join(import.meta.dirname, "../..");

/** The code of the app without its tests, by where it is. */
const sources = new Map(
  readdirSync(APP, { recursive: true, encoding: "utf8" })
    .filter((path) => /\.tsx?$/.test(path) && !/\.test\.tsx?$/.test(path))
    .sort()
    .map((path) => [path, readFileSync(join(APP, path), "utf8")]),
);
const here = [...sources].filter(([path]) =>
  path.startsWith("renderer/handoff/"),
);
const codeOf = (source: string) =>
  source.replaceAll(/\/\*[\s\S]*?\*\//g, "").replaceAll(/^\s*\/\/.*$/gm, "");
const using = (what: RegExp) =>
  [...sources]
    .filter(([, source]) => what.test(codeOf(source)))
    .map(([path]) => path);

test("the code is where these tests look for it", () => {
  expect(sources.size).toBeGreaterThan(200);
  expect(here.length).toBeGreaterThan(15);
});

test("handoff_copy: the screens say nothing that isn't in words.ts", () => {
  const own = here.flatMap(([path, source]) => {
    if (!path.endsWith(".tsx")) return [];
    const code = codeOf(source).replaceAll("=>", "");
    const between =
      code.match(/>[^<>{}()=;:]*[a-z]{2}[^<>{}()=;:]*<\//gi) ?? [];
    const said =
      code.match(/(aria-label|title|placeholder|label|alt)="[^"]+"/g) ?? [];
    return [...between, ...said].map((text) => `${path}: ${text}`);
  });
  expect(own).toEqual([]);
});

test("handoff_copy: no part of the app writes it with a hyphen", () => {
  expect(using(/\bhand(s|ed|ing)?-off/i)).toEqual([]);
});

test("one place starts a handoff, and it is behind the button", () => {
  expect(using(/"handoff\.confirm"/)).toEqual([
    // The main process lets it through only right after a click.
    "main/ipc.ts",
    // Its type.
    "preload/calls.ts",
    "renderer/handoff/data/handoffs.ts",
  ]);
  // Everything that begins a start, down to the click.
  expect(using(/\bconfirm: \(start\)/)).toEqual([
    "renderer/handoff/data/handoffs.ts",
  ]);
  expect(using(/handoffOf\([^)]*\)\s*\.start\(|\bhandoff\.start\(/)).toEqual([
    "renderer/handoff/start.ts",
  ]);
  expect(using(/\bstartShown\(/)).toEqual([
    "renderer/handoff/bar.tsx",
    "renderer/handoff/start.ts",
  ]);
  const bar = codeOf(sources.get("renderer/handoff/bar.tsx") ?? "");
  expect(bar.match(/\bstartShown\(/g)).toHaveLength(1);
  expect(bar).toMatch(/press=\{\(\) => void run\(\(\) => startShown\(/);
});

test("one place sends to a tool that is open, and it is behind a button of its own", () => {
  // To the one that the page shows. Nothing else can name another.
  expect(using(/\bsend_to\b/)).toEqual(["renderer/handoff/data/handoff.ts"]);
  expect(codeOf(sources.get("renderer/handoff/data/handoff.ts") ?? "")).toMatch(
    /send_to: open\.run\.id\b/,
  );
  expect(using(/handoffOf\([^)]*\)\s*\.send\(|\bhandoff\.send\(/)).toEqual([
    "renderer/handoff/start.ts",
  ]);
  const bar = codeOf(sources.get("renderer/handoff/bar.tsx") ?? "");
  expect(bar.match(/\bsendToOpen\(/g)).toHaveLength(1);
  expect(bar).toMatch(/press=\{\(\) => void run\(\(\) => sendToOpen\(/);
  // Nothing is typed into a terminal for it.
  for (const [path, source] of here)
    expect(codeOf(source), path).not.toMatch(/terminal\.input|\.paste\(/);
});

test("source_chosen_by_the_user_only: a plan document goes along after a click on it", () => {
  // One place asks for one, and it is what the user has chosen.
  expect(using(/kind: "document"/)).toEqual([
    "renderer/handoff/data/handoff.ts",
  ]);
  // One writes down which, and the other forgets one that was deleted.
  expect(using(/\bchange\([^)]*\{ document\b/)).toEqual([
    "renderer/handoff/data/briefs.ts",
    "renderer/handoff/data/handoffs.ts",
  ]);
  expect(using(/\btakeDocument\b/)).toEqual([
    "renderer/handoff/data/handoffs.ts",
    "renderer/handoff/document.tsx",
    "renderer/handoff/ways.tsx",
  ]);
  for (const path of ["document.tsx", "ways.tsx"]) {
    const code = codeOf(sources.get(`renderer/handoff/${path}`) ?? "");
    expect(code.match(/\btakeDocument\(/g), path).toHaveLength(1);
  }
  // At the document it is in the click itself.
  expect(codeOf(sources.get("renderer/handoff/ways.tsx") ?? "")).toMatch(
    /onClick=\{\(\) => \{\s*begin\(id\);\s*takeDocument\(id, document\.id\);/,
  );
  // On the page it is a button, or a line of its menu.
  const page = codeOf(sources.get("renderer/handoff/document.tsx") ?? "");
  expect(page).toMatch(
    /const use = \(id: string\) => takeDocument\(session, id\);/,
  );
  expect(page.match(/\buse\(/g)).toHaveLength(2);
  expect(page).toMatch(
    /onClick=\{\(\{ currentTarget \}\) => \{\s*use\(only\.id\);/,
  );
  expect(page).toMatch(/run: \(\) => \{\s*use\(id\);/);
});

test("nothing that the page shows is taken for markup", () => {
  for (const [path, source] of here)
    expect(codeOf(source), path).not.toMatch(
      /dangerouslySetInnerHTML|innerHTML|Markdown/,
    );
});
