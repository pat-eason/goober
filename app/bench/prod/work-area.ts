// How fast the work area is with as many tabs as it takes, in the built app:
// `pnpm -C app bench:work-area [--shown] [--times 20] [--out FILE]`.
//
// A session with 48 tabs in six panes, 16 of them terminals with a full screen.
// How long it takes to open it, to move a tab, and to draw a divider that is
// dragged. The report goes to bench/results/work-area.json. No limit is checked
// here: a number says something about the machine too.

import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { cpus, loadavg } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import type { LayoutNode, LayoutTab } from "@goober/protocol";
import type { Page } from "@playwright/test";
import type { Goober } from "../../e2e/goober.ts";
import { percentile, round, sleep } from "../shared.ts";

// The generated types name each other with .js, as a bundler wants it. Node
// alone looks for exactly that file.
registerHooks({
  resolve(name, context, next) {
    const generated = context.parentURL?.includes("/packages/protocol/src/");
    return next(generated ? name.replace(/\.js$/, ".ts") : name, context);
  },
});
const { Goober: App } = await import("../../e2e/goober.ts");
const { default: setup } = await import("../../e2e/setup.ts");
const { Workspace } = await import("../../e2e/workspace.ts");
const { Desk, paneOf, splitOf, tabOf } = await import("../../e2e/desk.ts");
const { tempDir } = await import(
  "../../src/main/engine/testing/stub-engine.ts"
);

const ROOT = resolve(import.meta.dirname, "../../..");
const { values } = parseArgs({
  options: {
    /** In front of everything, without taking the keyboard. */
    shown: { type: "boolean", default: false },
    times: { type: "string", default: "20" },
    out: { type: "string" },
  },
});
const times = Number(values.times);

const PROGRAMS = 16;
const FILES = 31;

type Desk = InstanceType<typeof Desk>;

/** 48 tabs, eight in each of six panes, with a terminal in front. */
async function fill(desk: Desk): Promise<void> {
  const { ws, session, project } = desk;
  const programs: LayoutTab[] = [];
  const line = "seq -f 'line %g of what a program wrote' 1 200; exec cat";
  for (let at = 0; at < PROGRAMS; at++)
    programs.push(tabOf("terminal", await desk.spawn("/bin/sh", "-c", line)));
  const { workspace } = await ws.call("project.get", { id: project });
  const folder = await ws.folder("shop");
  const others: LayoutTab[] = [tabOf("session", session)];
  await ws.scripted(async (engine) => {
    for (let at = 0; at < FILES; at++) {
      const path = `a page of the shop ${at}.txt`;
      writeFileSync(join(folder, path), "one\n");
      const file = await engine.call("work_layout.file_ref", {
        session_id: session,
        folder_id: workspace?.id,
        path,
      });
      const flags = { folder: `${workspace?.id}`, preview: false };
      const all = { ...flags, view: "whole" } as LayoutTab["flags"];
      others.push(tabOf("file", `${file.ref}`, all));
    }
  });
  const panes = Array.from({ length: 6 }, (_, at) =>
    paneOf(
      ...programs.filter((_, it) => it % 6 === at),
      ...others.filter((_, it) => it % 6 === at),
    ),
  ) as [LayoutNode, LayoutNode, LayoutNode, LayoutNode, LayoutNode, LayoutNode];
  const [a, b, c, d, e, f] = panes;
  const above = splitOf("row", a, splitOf("row", b, c), 0.3333);
  const below = splitOf("row", d, splitOf("row", e, f), 0.3333);
  await desk.arrange(splitOf("column", above, below));
}

const summary = (name: string, all: readonly number[]) => ({
  [`${name}_ms_median`]: round(percentile(all, 50), 1),
  [`${name}_ms_p95`]: round(percentile(all, 95), 1),
  [`${name}_ms_most`]: round(Math.max(...all), 1),
});

/** From the address to the tabs of all panes, and to the last of the screens. */
async function opened(desk: Desk): Promise<{ tabs: number; live: number }> {
  await desk.ws.open("home");
  // What the last one left behind is not part of this one.
  await sleep(300);
  return desk.page.evaluate(async (hash) => {
    const start = performance.now();
    location.hash = hash;
    const until = async (isThere: () => boolean) => {
      for (;;) {
        await new Promise(requestAnimationFrame);
        if (isThere()) return performance.now() - start;
      }
    };
    // Those without room in their row are in a list, which is not drawn yet.
    const tabs = await until(
      () =>
        document.querySelectorAll('[role="tab"][aria-selected="true"]')
          .length === 6,
    );
    const live = await until(() => {
      const panes = document.querySelectorAll(
        ".work-panel:not([hidden]) .terminal-pane",
      );
      return (
        panes.length === 6 &&
        [...panes].every(
          (pane) => (pane as HTMLElement).dataset.state === "live",
        )
      );
    });
    return { tabs, live };
  }, `#/terminals/${desk.project}/${desk.session}`);
}

/** How long a key press takes until the page is drawn with what comes of it. */
async function pressed(page: Page, keys: string[]): Promise<number[]> {
  await page.evaluate(() => {
    const seen: number[] = [];
    Object.assign(window, { seen });
    window.addEventListener(
      "keydown",
      ({ timeStamp, key }) => {
        if (key.length === 1 || !key.startsWith("Arrow")) return;
        requestAnimationFrame(() => {
          // The next task comes after the page is drawn.
          const { port1, port2 } = new MessageChannel();
          port1.onmessage = () => seen.push(performance.now() - timeStamp);
          port2.postMessage(undefined);
        });
      },
      { capture: true },
    );
  });
  for (let at = 0; at < times; at++) {
    await page.keyboard.press(keys[at % keys.length] as string);
    await sleep(150);
  }
  return page.evaluate(() => (window as unknown as { seen: number[] }).seen);
}

/** The time between two frames while a divider is dragged. */
async function dragged(page: Page): Promise<number[]> {
  const line = page.getByRole("separator").first();
  const box = await line.boundingBox();
  if (box === null) throw new Error("there is no line");
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  const isUpright = box.height > box.width;
  await page.evaluate(() => {
    const frames: number[] = [];
    const state = { frames, isOver: false };
    Object.assign(window, { state });
    let before = performance.now();
    const next = () => {
      const now = performance.now();
      frames.push(now - before);
      before = now;
      if (!state.isOver) requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
  });
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let step = 1; step <= 160; step++) {
    const by = 120 * Math.sin(step / 12);
    await page.mouse.move(isUpright ? x + by : x, isUpright ? y : y + by);
  }
  await page.mouse.up();
  return page.evaluate(() => {
    const { state } = window as unknown as {
      state: { frames: number[]; isOver: boolean };
    };
    state.isOver = true;
    // The first one began before the pointer was there.
    return state.frames.slice(1);
  });
}

async function run(goober: Goober, folders: string) {
  const ws = new Workspace(goober, folders);
  await ws.launch();
  await goober.app.evaluate(({ BrowserWindow }, shown) => {
    const [window] = BrowserWindow.getAllWindows();
    window?.setContentSize(1440, 900);
    if (!shown) return;
    window?.setTitle("Goober benchmark (do not touch)");
    window?.setAlwaysOnTop(true);
    window?.showInactive();
  }, values.shown);
  const desk = await Desk.open(ws);
  await fill(desk);
  await ws.goober.close();
  await ws.launch();

  const first = await opened(desk);
  const all = [];
  for (let at = 0; at < times; at++) all.push(await opened(desk));

  // One place further in its row, and back.
  await desk.tabs.first().focus();
  const inRow = await pressed(desk.page, [
    "Alt+Shift+Meta+ArrowRight",
    "Alt+Shift+Meta+ArrowLeft",
  ]);
  const frames = await dragged(desk.page);
  const display = await goober.app.evaluate(({ screen, powerMonitor }) => ({
    display_hz: screen.getPrimaryDisplay().displayFrequency,
    display_scale: screen.getPrimaryDisplay().scaleFactor,
    on_battery: powerMonitor.isOnBatteryPower(),
    electron: process.versions.electron,
    chrome: process.versions.chrome,
  }));
  return {
    open_first_tabs_ms: round(first.tabs, 1),
    open_first_live_ms: round(first.live, 1),
    ...summary(
      "open_tabs",
      all.map(({ tabs }) => tabs),
    ),
    ...summary(
      "open_live",
      all.map(({ live }) => live),
    ),
    ...summary("move", inRow),
    ...summary("divider_frame", frames),
    divider_frames: frames.length,
    ...display,
  };
}

// The display must not go to sleep. This ends by itself when this process does.
spawn("/usr/bin/caffeinate", ["-d", "-i", "-w", String(process.pid)], {
  stdio: "ignore",
}).unref();
await setup();
const [dir, folders] = [await tempDir(), await tempDir()];
mkdirSync(join(dir, "home"));
const goober = new App(dir);
try {
  const report = {
    scenario: "work-area",
    measured_at: new Date().toISOString(),
    cpu: cpus()[0]?.model,
    /** A hidden window is drawn like any other, but on no display. */
    window: values.shown ? "shown" : "hidden",
    times,
    ...(await run(goober, folders)),
    load_average: loadavg().map((n) => round(n, 2)),
  };
  const file = values.out ?? join(ROOT, "bench/results/work-area.json");
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
  console.log(file);
  console.log(JSON.stringify(report, null, 2));
} finally {
  await goober.end();
  rmSync(folders, { recursive: true, force: true });
}
