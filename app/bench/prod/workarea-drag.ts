// How well a dragged tab follows the pointer with as many tabs as there is room
// for, in the built app:
// `pnpm -C app bench:workarea-drag [--shown] [--times 20] [--out FILE]`.
//
// A session with 48 tabs in six panes, 12 of them terminals with a full screen. A
// tab goes over all the places there are while the places it would make are drawn,
// and then it lands. The report goes to bench/results/workarea-drag.json. No limit
// is checked here, because a number says something about the machine too. A value
// that could not be measured is a mistake, and then there is no report.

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
if (!Number.isInteger(times) || times < 1)
  throw new Error("--times is a count");

const TERMINALS = 12;
const FILES = 35;

type Desk = InstanceType<typeof Desk>;

/** 48 tabs, eight in each of six panes, with a terminal in front. */
async function fill(desk: Desk): Promise<LayoutNode> {
  const { ws, session, project } = desk;
  const terminals: LayoutTab[] = [];
  const line = "seq -f 'line %g of what a program wrote' 1 200; exec cat";
  for (let at = 0; at < TERMINALS; at++)
    terminals.push(tabOf("terminal", await desk.spawn("/bin/sh", "-c", line)));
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
  const pane = (at: number) =>
    paneOf(
      ...terminals.filter((_, it) => it % 6 === at),
      ...others.filter((_, it) => it % 6 === at),
    );
  const row = (from: number) =>
    splitOf(
      "row",
      pane(from),
      splitOf("row", pane(from + 1), pane(from + 2)),
      0.3333,
    );
  const layout = splitOf("column", row(0), row(3));
  await desk.arrange(layout);
  return layout;
}

const summary = (name: string, all: readonly number[]) => {
  if (all.length === 0 || !all.every(Number.isFinite))
    throw new Error(`there is no value for ${name}`);
  return {
    [`${name}_ms_median`]: round(percentile(all, 50), 1),
    [`${name}_ms_p95`]: round(percentile(all, 95), 1),
    [`${name}_ms_worst`]: round(Math.max(...all), 1),
  };
};

interface Seen {
  /** Between two pictures, while the tab is on its way. */
  frames: number[];
  /** From a move of the pointer until the page is drawn with it. */
  follows: number[];
  /** From letting go until the page is drawn with the new panes. */
  drawn: number[];
  /** From letting go until the app says that it is stored. */
  stored: number[];
}

/** Have the page write down how long everything takes. */
const watch = (page: Page) =>
  page.evaluate(() => {
    const seen: Seen = { frames: [], follows: [], drawn: [], stored: [] };
    Object.assign(window, { seen });
    /** The next task after a picture comes once the page is drawn. */
    const onceDrawn = (then: () => void) =>
      requestAnimationFrame(() => {
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = then;
        port2.postMessage(undefined);
      });
    const isDragged = () => document.querySelector(".drag-chip") !== null;
    let before: number | undefined;
    const next = () => {
      const now = performance.now();
      if (before !== undefined && isDragged()) seen.frames.push(now - before);
      before = isDragged() ? now : undefined;
      requestAnimationFrame(next);
    };
    requestAnimationFrame(next);

    let letGo: number | undefined;
    const listen = { capture: true };
    window.addEventListener(
      "pointermove",
      ({ timeStamp }) => {
        if (isDragged())
          onceDrawn(() => seen.follows.push(performance.now() - timeStamp));
      },
      listen,
    );
    window.addEventListener(
      "pointerup",
      ({ timeStamp }) => {
        if (!isDragged()) return;
        letGo = timeStamp;
        onceDrawn(() => seen.drawn.push(performance.now() - timeStamp));
      },
      listen,
    );
    new MutationObserver(() => {
      const isSaid = document
        .querySelector(".toast")
        ?.textContent?.startsWith("Moved");
      if (letGo === undefined || !isSaid) return;
      seen.stored.push(performance.now() - letGo);
      letGo = undefined;
    }).observe(document.body, { childList: true, subtree: true });
  });

/** Over all the panes and their sides, and then to the right side of the area. */
async function drag(desk: Desk): Promise<void> {
  const { page } = desk;
  const area = await page.locator(".work-area").boundingBox();
  const tab = await page.locator(".tab-row .tab").first().boundingBox();
  if (area === null || tab === null) throw new Error("there is nothing there");
  await page.mouse.move(tab.x + 12, tab.y + tab.height / 2);
  await page.mouse.down();
  const STEPS = 240;
  for (let step = 1; step <= STEPS; step++) {
    const part = step / STEPS;
    // From left to right while it goes up and down.
    const down = 0.5 - 0.46 * Math.cos(part * 10 * Math.PI);
    await page.mouse.move(
      area.x + 10 + part * (area.width - 20),
      area.y + down * area.height,
    );
  }
  await page.mouse.move(area.x + area.width - 4, area.y + area.height / 2);
  await page.mouse.up();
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
  const { page } = desk;
  await fill(desk);
  await page.waitForFunction(
    () =>
      document.querySelectorAll(
        '.work-panel:not([hidden]) .terminal-pane[data-state="live"]',
      ).length === 6,
  );
  const { layout } = await desk.stored();
  const isBack = async () =>
    JSON.stringify((await desk.stored()).layout) === JSON.stringify(layout);

  // The first one is slower, because nothing was drawn before. It counts too.
  await watch(page);
  for (let at = 0; at < times; at++) {
    await drag(desk);
    await page.waitForFunction(
      (count) =>
        (window as unknown as { seen: Seen }).seen.stored.length > count,
      at,
    );
    await desk.press("Meta+z");
    for (let wait = 0; !(await isBack()); wait++) {
      if (wait === 100) throw new Error("it was not undone");
      await sleep(50);
    }
    await sleep(200);
  }
  const seen = await page.evaluate(
    () => (window as unknown as { seen: Seen }).seen,
  );
  if (seen.drawn.length !== times || seen.stored.length !== times)
    throw new Error("not every tab has landed");
  const display = await goober.app.evaluate(({ screen, powerMonitor }) => ({
    display_hz: screen.getPrimaryDisplay().displayFrequency,
    display_scale: screen.getPrimaryDisplay().scaleFactor,
    on_battery: powerMonitor.isOnBatteryPower(),
    electron: process.versions.electron,
    chrome: process.versions.chrome,
  }));
  return {
    ...summary("frame", seen.frames),
    ...summary("follow", seen.follows),
    ...summary("drop_to_drawn", seen.drawn),
    ...summary("drop_to_stored", seen.stored),
    frames: seen.frames.length,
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
    scenario: "workarea-drag",
    measured_at: new Date().toISOString(),
    cpu: cpus()[0]?.model,
    /** A hidden window is drawn like any other, but on no display. */
    window: values.shown ? "shown" : "hidden",
    tabs: TERMINALS + FILES + 1,
    terminals: TERMINALS,
    times,
    ...(await run(goober, folders)),
    load_average: loadavg().map((n) => round(n, 2)),
  };
  const file = values.out ?? join(ROOT, "bench/results/workarea-drag.json");
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
  console.log(file);
  console.log(JSON.stringify(report, null, 2));
} finally {
  await goober.end();
  rmSync(folders, { recursive: true, force: true });
}
