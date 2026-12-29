// What must stay out of the work area, read from the code itself. A tab leads the
// user to a program. It never speaks for one, and never answers one.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const RENDERER = join(import.meta.dirname, "..");

/** The code of the app without its tests, by where it is. */
const sources = new Map(
  readdirSync(RENDERER, { recursive: true, encoding: "utf8" })
    .filter((path) => /\.tsx?$/.test(path))
    .filter((path) => !/\.test\.tsx?$|\/testing\//.test(path))
    .sort()
    .map((path) => [path, readFileSync(join(RENDERER, path), "utf8")]),
);
const within = (folder: string) =>
  [...sources].filter(([path]) => path.startsWith(`${folder}/`));
/** Comments can name what the code must not do. */
const codeOf = (source: string) =>
  source.replaceAll(/\/\*[\s\S]*?\*\//g, "").replaceAll(/^\s*\/\/.*$/gm, "");
const using = (what: RegExp, files: Iterable<[string, string]> = sources) =>
  [...files]
    .filter(([, source]) => what.test(codeOf(source)))
    .map(([path]) => path);

test("the code is where these tests look for it", () => {
  expect(sources.size).toBeGreaterThan(100);
  expect(within("workarea").length).toBeGreaterThan(20);
});

test("kind_icons_fixed: only one component draws the icon of a kind", () => {
  const icon = sources.get("workarea/kinds/icon.tsx") ?? "";
  const drawn = [...icon.matchAll(/ d="([^"]+)"/g)].map((it) => it[1]);
  expect(drawn.length).toBeGreaterThanOrEqual(6);
  for (const path of drawn) {
    const found = [...sources].filter(([, it]) => it.includes(path as string));
    expect(found.map(([path]) => path)).toEqual(["workarea/kinds/icon.tsx"]);
  }
  expect(using(/className=[^>]*kind-icon/)).toEqual([
    "workarea/kinds/icon.tsx",
  ]);
  // It takes the kind, and nothing that somebody wrote.
  for (const [path, source] of within("workarea"))
    for (const [, props] of source.matchAll(/<KindIcon\s([^/]*)\/>/g))
      expect(props?.trim(), path).toMatch(/^kind=(\{[\w.]+\}|"\w+")( named)?$/);
});

test("open_tab_places: only what the user does opens a tab or starts a terminal", () => {
  // Whoever is new in these lists says in a review which click or key it is. An
  // event, a program or an agent never is a reason.
  expect(using(/\bopenTab\(/)).toEqual([
    // A click on a file in the drawer, or Return.
    "files/open.ts",
    // A click on "Start Claude Code", below what it gets. The engine has started
    // it by then, and the tab is the way to it.
    "handoff/start.ts",
    // A click on "Send", below all of what goes to a new coding agent.
    "review/send/send.ts",
    // Somebody followed a link, or typed an address.
    "session/address.ts",
    // A click on a thread: on the map, below a message, or "Start a thread".
    "threads/open.ts",
    // "Claude Code" in the "+" menu or its key, and "Go on".
    "workarea/kinds/start-run.ts",
    "workarea/kinds/terminal.tsx",
    "workarea/open-tab.ts",
    // A click on "Plan": in the "+" menu, or on the number of tasks.
    "workarea/plan/open.ts",
  ]);
  expect(using(/\bopenPlan\(/)).toEqual([
    // A click on "Hand off", above a conversation or below one of its messages.
    "handoff/ways.tsx",
    "tasks/to-plan.tsx",
    // A click on "Open the plan", below a message that suggests tasks.
    "tasks/under.tsx",
    "workarea/area.tsx",
    "workarea/plan/open.ts",
  ]);
  // The same for those that show a thread in a tab that is there.
  expect(using(/\bturnTab\(/)).toEqual([
    "threads/open.ts",
    "workarea/open-tab.ts",
  ]);
  // A session that begins takes the tabs along that were there before it.
  expect(using(/"work_layout\.adopt"/)).toEqual(["session/begin.ts"]);
  expect(using(/\bstartTerminal\(/)).toEqual([
    "workarea/kinds/terminal.tsx",
    // What a click has asked for, at once or when the folder is there.
    "workspaces/when-ready.ts",
  ]);
  expect(using(/\bstartWork\(/)).toEqual([
    // An entry of the "+" menu, or its key.
    "workarea/area.tsx",
    "workspaces/making.ts",
    "workspaces/when-ready.ts",
  ]);
  expect(using(/\bgoAndStart\(/)).toEqual([
    "session/start-in.ts",
    "workspaces/making.ts",
    // "Create project".
    "workspaces/new-project.tsx",
  ]);
  expect(using(/\b(startIn|startHere|startThere)\(/)).toEqual([
    // An entry in the menu of a project or a session.
    "nav/row-menu.tsx",
    // A row of the search that says so.
    "search/work.ts",
    "session/start-in.ts",
    // A button below "Start with".
    "session/start-with.tsx",
    // "Create project".
    "workspaces/new-project.tsx",
  ]);
  // A session without agents comes with what the user starts in it.
  expect(using(/\bbeginSessionFor\(/)).toEqual([
    "session/begin.ts",
    "session/start-in.ts",
    // What has changed, where no session shows it yet.
    "work/go.ts",
    "workspaces/new-project.tsx",
  ]);
  expect(using(/\bopenShell\(/)).toEqual([
    "terminal/data.ts",
    "workarea/kinds/terminal.tsx",
  ]);
  expect(using(/"terminal\.spawn"/)).toEqual(["terminal/data.ts"]);
  expect(using(/\bstartRun\(/)).toEqual([
    "workarea/kinds/start-run.ts",
    "workspaces/when-ready.ts",
  ]);
  expect(using(/\bgoOnWith\(/)).toEqual([
    // An entry of the "+" menu.
    "workarea/area.tsx",
    // The button below one that has ended.
    "workarea/kinds/coding-run.tsx",
    "workarea/kinds/start-run.ts",
  ]);
  expect(using(/\bgoOnWithAll\(/)).toEqual([
    // "Go on" on Home, for one or for all that a restart has ended.
    "inbox/go-on.tsx",
    "workarea/kinds/start-run.ts",
  ]);
  expect(using(/"coding_run\.(start|resume)"/)).toEqual([
    "workarea/kinds/start-run.ts",
  ]);
  expect(using(/"work_layout\.take"/)).toEqual(["workarea/area.tsx"]);
  // Whatever hears events knows nothing about opening.
  const hears = using(/\b(listen|follow|onEvent)\(/, within("workarea"));
  expect(hears.length).toBeGreaterThan(0);
  for (const path of hears)
    expect(sources.get(path), path).not.toMatch(/open-tab|openIn|goTo\(/);
});

test("foreign_drops_ignored: only the pointer of the user drags, and the page takes no drops", () => {
  // The two that begin are a tab and the empty part of a row, when pressed.
  expect(using(/\bgrab\(/)).toEqual(["workarea/tab-row.tsx"]);
  const row = codeOf(sources.get("workarea/tab-row.tsx") ?? "");
  expect(row.match(/\bgrab\(/g)).toHaveLength(2);
  expect(row.match(/onPointerDown=\{[^}]*\bgrab\(/g)).toHaveLength(2);
  expect(using(/\buseGrab\(/)).toEqual([
    "workarea/area.tsx",
    "workarea/drag/drag.tsx",
  ]);
  // Whatever hears the pointer asks first whether it is one.
  const drag = codeOf(sources.get("workarea/drag/drag.tsx") ?? "");
  expect(drag.match(/isTrusted/g)?.length).toBeGreaterThanOrEqual(3);
  // What another app or a page drags has no way in. Neither has its data. A drop
  // comes only where "dragover" is heard, and a task can be dropped from a list,
  // so that word alone means nothing.
  expect(using(/\bon(Drag|Drop)\w*=|\bdraggable\b/)).toEqual([]);
  expect(using(/"drag\w*"|\bDataTransfer\b/)).toEqual([]);
  expect(using(/\b(addEventListener|listen|on)\(\s*"drop"/)).toEqual([]);
  // One place decides where something lands, and one stores it.
  expect(using(/\bplanDrop\(/)).toEqual([
    "workarea/drag/moves.ts",
    "workarea/drag/places.ts",
    "workarea/layout/plan-drop.ts",
  ]);
  expect(using(/\bmakeMove\(/)).toEqual([
    "workarea/area.tsx",
    "workarea/drag/moves.ts",
  ]);
});

test("tab_never_answers:the work area sends no text and no decision to a run", () => {
  const ASKED = [
    "coding_run.get",
    "coding_run.list",
    // It ends one that is at rest, when the user closes its tab.
    "coding_run.park",
    // Without a text for it, as the types of preload/calls.ts have it.
    "coding_run.resume",
    // That the user has looked. The run hears nothing of it.
    "coding_run.seen",
    // Without a text as well.
    "coding_run.start",
    // The documents of a plan. A run hears nothing of them.
    "docs.archive",
    "docs.create",
    "docs.get",
    "docs.history",
    "docs.leave",
    "docs.list",
    "docs.move",
    "docs.purge",
    "docs.rename",
    "docs.restore",
    "docs.save",
    "docs.seen",
    "docs.take",
    "docs.unarchive",
    "work_layout.elsewhere",
    "work_layout.find",
    "work_layout.get",
    "work_layout.marks",
    "work_layout.set",
    "work_layout.take",
  ];
  const asked = new Set<string | undefined>();
  for (const [path, source] of within("workarea")) {
    const code = codeOf(source);
    const literal = [...code.matchAll(/\bcall\(\s*"([\w.]+)"/g)];
    // One that is put together could be any.
    expect(code.match(/\bcall\(/g) ?? [], path).toHaveLength(literal.length);
    for (const it of literal) asked.add(it[1]);
    expect(code, path).not.toMatch(/goober\.(invoke|terminalPort)|\.input\(/);
    // What is typed into a terminal goes there from its own pane alone.
    expect(code, path).not.toMatch(/\b(paste|sendText|typeInto)\(/);
  }
  expect([...asked].sort()).toEqual(ASKED);
});

test("program_titles_off: nobody listens to what a program calls itself", () => {
  expect(using(/\bon(TitleChange|Bell|IconNameChange)\b/)).toEqual([]);
  // The kinds have their names from the user, the engine's ids and closed lists.
  for (const [path, source] of within("workarea/kinds"))
    expect(codeOf(source), path).not.toMatch(/\b(argv|command|prompt|brief)\b/);
});
