// What must stay out of the drawer and the tab of a file, read from the code
// itself. They only show what is there, and it is the folder of the project.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const RENDERER = join(import.meta.dirname, "..");

/** Comments can name what the code must not do. */
const codeOf = (source: string) =>
  source.replaceAll(/\/\*[\s\S]*?\*\//g, "").replaceAll(/^\s*\/\/.*$/gm, "");
/** The code of the app without its tests, by where it is. */
const sources = new Map(
  readdirSync(RENDERER, { recursive: true, encoding: "utf8" })
    .filter((path) => /\.tsx?$/.test(path))
    .filter((path) => !/\.test\.tsx?$|\/testing\//.test(path))
    .sort()
    .map((path) => [path, codeOf(readFileSync(join(RENDERER, path), "utf8"))]),
);
const own = [...sources].filter(([path]) => /^(drawer|files)\//.test(path));
const using = (what: RegExp) =>
  [...sources].filter(([, code]) => what.test(code)).map(([path]) => path);

test("the code is where these tests look for it", () => {
  expect(own.length).toBeGreaterThan(20);
  expect(own.map(([path]) => path)).toContain("files/open.ts");
});

test("they only look: nothing that they ask for changes a file", () => {
  const asked = new Set<string | undefined>();
  for (const [path, code] of own) {
    const literal = [...code.matchAll(/\bcall\(\s*"([\w.]+)"/g)];
    // One that is put together could be any.
    expect(code.match(/\bcall\(/g) ?? [], path).toHaveLength(literal.length);
    for (const it of literal) asked.add(it[1]);
    expect(code, path).not.toMatch(/goober\.invoke/);
  }
  expect([...asked].sort()).toEqual([
    "files.diff",
    "files.list",
    // That the user has looked. It says nothing about the file.
    "files.mark_viewed",
    "files.read",
    "files.search",
    "files.unmark_viewed",
    "files.unwatch",
    "files.viewed_list",
    "files.watch",
    "pr.refresh",
    "pr.status",
    "pr.unwatch",
    "pr.watch",
    // Whether Goober may ask. It says nothing to GitHub.
    "project.set_pr_status",
    "work_layout.file_ref",
    "workspace.changes",
    "workspace.folders",
  ]);
});

test("drawer_folder_states: which folder it is comes from one answer of the engine", () => {
  expect(using(/"workspace\.folders"/)).toEqual(["drawer/data/folders.ts"]);
  for (const [path, code] of own)
    expect(code, path).not.toMatch(/\.workspace\b|\bworkspace_of\b/);
});

test("drawer_not_a_mode: the lists are in the drawer, and nowhere else", () => {
  // The other one only looks whether a file is there that a program named.
  expect(using(/"files\.list"/)).toEqual([
    "drawer/data/open.ts",
    "files/printed.ts",
  ]);
  expect(using(/"workspace\.changes"/)).toEqual(["drawer/data/changes.ts"]);
  const kinds = using(/\bregisterKind\(/).filter((it) => it !== KINDS);
  expect(kinds).toEqual([
    "workarea/kinds/coding-run.tsx",
    "workarea/kinds/file.tsx",
    "workarea/kinds/plan.tsx",
    "workarea/kinds/session.tsx",
    "workarea/kinds/terminal.tsx",
    "workarea/kinds/thread.tsx",
  ]);
  // The top bar has one button for it, and nothing that turns the screen into
  // another one.
  expect(using(/<Slot name="drawer"/)).toEqual(["drawer/drawer.tsx"]);
  for (const path of ["shell/shell.tsx", "nav/trail.tsx"])
    expect(sources.get(path), path).not.toMatch(
      /role="(tablist|radiogroup)"|aria-pressed|type="radio"/,
    );
});
const KINDS = "workarea/kinds/kinds.ts";

test("drawer_shared_folder: they never say that something is the session's", () => {
  for (const [path, code] of own)
    expect(code, path).not.toMatch(/(this|the|your) session/i);
});

test("nothing of a file is stored by the page, and none is more than text", () => {
  for (const [path, code] of own)
    expect(code, path).not.toMatch(
      /localStorage|sessionStorage|indexedDB|caches\.|document\.cookie|innerHTML|InnerHTML|console\./,
    );
});

// The pull request ------------------------------------------------------------------

const PR = "drawer/pull-request/";
const ofPr = own.filter(([path]) => path.startsWith(PR));

test("to turn it on has one way, which starts with a click on what says so", () => {
  expect(using(/"project\.set_pr_status"/)).toEqual([`${PR}data/switch.ts`]);
  // The button below the notice, and the switch in the settings.
  expect(using(/\bsetPullRequestStatus\(\s*project\b/)).toEqual([
    `${PR}pane.tsx`,
    `${PR}setting.tsx`,
  ]);
  expect(using(/\bsetPullRequestStatus\b/)).toHaveLength(3);
  expect(using(/"pr\.(watch|unwatch|refresh)"/)).toEqual([`${PR}data/open.ts`]);
});

test("check_makes_no_noise: nothing of it gets to the inbox, to a tab or out of the window", () => {
  expect(ofPr.length).toBeGreaterThan(10);
  for (const [path, code] of ofPr) {
    // Only the clock that everything on the screen shares.
    const inbox = [...code.matchAll(/import ([^;]*?) from "[^"]*\/inbox\//g)];
    for (const [, names] of inbox) expect(names, path).toBe("{ useTime }");
    expect(code, path).not.toMatch(
      /Notification|\btoast\b|data-waiting|\bbadge\b|document\.title|workarea\/(data|kinds)/i,
    );
  }
  // Amber says that somebody waits for the user, and a check does not.
  const css = readFileSync(join(RENDERER, `${PR}pull-request.css`), "utf8");
  expect(css).not.toMatch(/waiting/);
});

test("row_click_opens_link_safely: there is one link in it, and nothing else opens an address", () => {
  const links = ofPr.filter(([, code]) => /<a\b|\bhref=/.test(code));
  expect(links.map(([path]) => path)).toEqual([`${PR}link.tsx`]);
  for (const [path, code] of ofPr)
    expect(code, path).not.toMatch(
      /window\.open|location\b|openLink|openExternal|ButtonLink|\.click\(/,
    );
});

test("one subscription of the page hears what is watched, and it is the shared one", () => {
  // The engine tells it to no other, so with two of them one would be deaf.
  expect(using(/(?<!#)\bhear\(/)).toEqual(["nav/data/workspace.ts"]);
  expect(using(/goober\.subscribe\(/)).toEqual(["shell/engine.ts"]);
});
