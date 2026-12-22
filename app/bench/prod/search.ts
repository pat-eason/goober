// How fast the search answers with a lot to look through, in the built app:
// `pnpm -C app bench:search [--shown] [--documents 200000] [--out FILE]`.
//
// Somebody types words of a few letters, one key after the other. What counts is
// the time from each key to the frame with the list about it, and how long the
// frames take meanwhile. The report goes to bench/results/search-app.json, and
// the command fails when a number is over its limit. See "The search of the app"
// in bench/shell/README.md.

import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { cpus, loadavg } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import type { Page } from "@playwright/test";
import type { Goober } from "../../e2e/goober.ts";
import { percentile, round, SMOOTH_FRAME_MS, sleep } from "../shared.ts";

// The generated types name each other with .js, as a bundler wants it. Node
// alone looks for exactly that file.
registerHooks({
  resolve(name, context, next) {
    const generated = context.parentURL?.includes("/packages/protocol/src/");
    return next(generated ? name.replace(/\.js$/, ".ts") : name, context);
  },
});
const { Goober: App } = await import("../../e2e/goober.ts");
const { Workspace } = await import("../../e2e/workspace.ts");
const { tempDir } = await import(
  "../../src/main/engine/testing/stub-engine.ts"
);

const ROOT = resolve(import.meta.dirname, "../../..");
/** As fast as the one that people get, and it never asks for the Keychain. */
const ENGINE = join(ROOT, "target/test-providers/release/goober-engine");
const LIMITS = {
  key_to_list_p95_ms: 150,
  key_to_list_again_p95_ms: 150,
  frame_p95_ms: SMOOTH_FRAME_MS,
};

const { values } = parseArgs({
  options: {
    /** In front of everything, without taking the keyboard. */
    shown: { type: "boolean", default: false },
    documents: { type: "string", default: "200000" },
    /** How many times somebody looks for something. */
    searches: { type: "string", default: "60" },
    /** Between two keys, in milliseconds. */
    pause: { type: "string", default: "120" },
    out: { type: "string" },
  },
});
const searches = Number(values.searches);
const pause = Number(values.pause);

interface Key {
  text: string;
  at: number;
}
interface Took {
  letters: number;
  ms: number;
}
interface Watch {
  /** From each key to the frame that has everything there is for it. */
  complete: Took[];
  /** The same for the first list about it, which can say that more comes. */
  first: Took[];
  frames: number[];
  /** Keys that still wait for each of the two. */
  open: { complete: Key[]; first: Key[] };
  counts: boolean;
}

/** Runs in the page. */
function watch(): void {
  const all: Watch = {
    complete: [],
    first: [],
    frames: [],
    open: { complete: [], first: [] },
    counts: false,
  };
  Object.assign(window, { watch: all });
  let last = performance.now();
  const frame = (now: number) => {
    if (all.counts) all.frames.push(now - last);
    last = now;
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  addEventListener(
    "input",
    ({ target, timeStamp }) => {
      if (!all.counts || !(target instanceof HTMLInputElement)) return;
      const key = { text: target.value, at: timeStamp };
      all.open.complete.push(key);
      all.open.first.push(key);
    },
    { capture: true },
  );
  const note = (what: "complete" | "first", about: string | undefined) => {
    // This key, and those before it that never got a list.
    const last = all.open[what].findLastIndex(({ text }) => text === about);
    const done = all.open[what].splice(0, last + 1);
    if (done.length === 0) return;
    // The next frame draws it, and what comes after that frame is after it.
    requestAnimationFrame(() => {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = () => {
        const now = performance.now();
        for (const { text, at } of done)
          all[what].push({ letters: text.length, ms: now - at });
      };
      port2.postMessage(null);
    });
  };
  const look = () => {
    const found = document.querySelector<HTMLElement>(".search-found");
    if (found === null) return;
    const { about, missing } = found.dataset;
    note("first", about);
    if (missing === undefined) note("complete", about);
  };
  new MutationObserver(look).observe(document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["data-about", "data-missing"],
  });
}

const read = (page: Page) =>
  page.evaluate(() => (window as unknown as { watch: Watch }).watch);

/** Always the same numbers, so that two runs look for the same words. */
function dice(seed: number): (below: number) => number {
  let state = seed;
  return (below) => {
    state = (state * 48_271) % 2_147_483_647;
    return state % below;
  };
}

const spread = (times: number[]) => ({
  samples: times.length,
  p50_ms: round(percentile(times, 50), 1),
  p95_ms: round(percentile(times, 95), 1),
  p99_ms: round(percentile(times, 99), 1),
  max_ms: round(Math.max(...times), 1),
});

function byLength(all: Took[]) {
  const of = (is: (letters: number) => boolean) =>
    spread(all.filter(({ letters }) => is(letters)).map(({ ms }) => ms));
  return {
    all: of(() => true),
    one_letter: of((letters) => letters === 1),
    two_letters: of((letters) => letters === 2),
    more: of((letters) => letters > 2),
  };
}

async function run(goober: Goober, folders: string) {
  const started = performance.now();
  await goober.launch({
    engine: ENGINE,
    env: values.shown ? { GOOBER_WINDOW: "inactive" } : {},
  });
  await goober.connected();
  const { page } = goober;
  await page.locator(".sidebar .search-button").waitFor();
  const start_ms = round(performance.now() - started, 0);
  const ws = new Workspace(goober, folders);
  await goober.app.evaluate(({ BrowserWindow }, shown) => {
    const [window] = BrowserWindow.getAllWindows();
    window?.setContentSize(1440, 900);
    if (!shown) return;
    window?.setTitle("Goober benchmark (do not touch)");
    window?.setAlwaysOnTop(true);
    window?.showInactive();
  }, values.shown);
  const first = await ws.call("session.list", {});
  const items = [...first.items];
  for (let { next } = first; next !== null; ) {
    const page = await ws.call("session.list", { after: next });
    items.push(...page.items);
    next = page.next;
  }
  // Words of titles, which are used as often as those of everything else.
  const titles = items.flatMap(({ title }) =>
    title && title !== "purged" ? [title.text] : [],
  );
  await page.evaluate(watch);
  await page.keyboard.press("Meta+K");
  await page.locator(".search [role=option]").first().waitFor();
  await sleep(2000);

  const pick = dice(7);
  const looked = Array.from({ length: searches }, () => {
    const words = (titles[pick(titles.length)] ?? "").split(" ").slice(0, 2);
    return words.join(" ").slice(0, 12);
  });
  const typeAll = async () => {
    await page.evaluate(() => {
      (window as unknown as { watch: Watch }).watch.counts = true;
    });
    for (const words of looked) {
      for (const key of words) {
        await page.keyboard.press(key === " " ? "Space" : key);
        await sleep(pause);
      }
      // They look at it, and then for something else.
      await sleep(400);
      await page.keyboard.press("Meta+A");
    }
    await page.waitForFunction(
      () =>
        (window as unknown as { watch: Watch }).watch.open.complete.length ===
        0,
    );
    await sleep(500);
    const all = await read(page);
    await page.evaluate(() => {
      const { watch } = window as unknown as { watch: Watch };
      Object.assign(watch, { complete: [], first: [], frames: [] });
    });
    return all;
  };
  // Nobody has looked for these yet, so the engine reads the index from the
  // drive. The second time most of it is in memory.
  const cold = await typeAll();
  const warm = await typeAll();
  const frames = [...cold.frames, ...warm.frames];
  // Once more without the app, one after the other.
  await page.keyboard.press("Escape");
  const engine: Took[] = [];
  for (const words of looked) {
    for (let letters = 1; letters <= words.length; letters++) {
      const asked = performance.now();
      await ws.call("search.query", { text: words.slice(0, letters) });
      engine.push({ letters, ms: performance.now() - asked });
    }
  }
  const display = await goober.app.evaluate(({ screen, powerMonitor }) => ({
    display_hz: screen.getPrimaryDisplay().displayFrequency,
    display_scale: screen.getPrimaryDisplay().scaleFactor,
    on_battery: powerMonitor.isOnBatteryPower(),
    electron: process.versions.electron,
    chrome: process.versions.chrome,
  }));
  return {
    sessions: items.length,
    sessions_without_title: items.length - titles.length,
    app_start_ms: start_ms,
    key_to_list_p95_ms: byLength(cold.complete).all.p95_ms,
    key_to_list_again_p95_ms: byLength(warm.complete).all.p95_ms,
    frame_p95_ms: round(percentile(frames, 95), 1),
    key_to_list: byLength(cold.complete),
    key_to_first_list: byLength(cold.first),
    key_to_list_again: byLength(warm.complete),
    key_to_first_list_again: byLength(warm.first),
    engine_alone: byLength(engine),
    frames: spread(frames),
    ...display,
  };
}

// The display must not go to sleep. This ends by itself when this process does.
spawn("/usr/bin/caffeinate", ["-d", "-i", "-w", String(process.pid)], {
  stdio: "ignore",
}).unref();
const cargo = (args: string[], env: Record<string, string> = {}) =>
  execFileSync("cargo", args, {
    cwd: ROOT,
    stdio: "inherit",
    env: { ...process.env, ...env },
  });
cargo([
  "build",
  "--quiet",
  "--release",
  "-p",
  "goober-engine",
  "--features",
  "test-providers",
  "--target-dir",
  "target/test-providers",
]);
const [dir, folders] = [await tempDir(), await tempDir()];
const goober = new App(dir);
try {
  const filling = ["--release", "-p", "goober-search", "--test", "latency"];
  cargo(["test", "--quiet", ...filling, "search_fill", "--", "--ignored"], {
    GOOBER_SEARCH_INTO: dir,
    GOOBER_SEARCH_DOCS: values.documents,
  });
  mkdirSync(join(dir, "home"));
  const report = {
    scenario: "search-app",
    measured_at: new Date().toISOString(),
    cpu: cpus()[0]?.model,
    /** A hidden window is drawn like any other, but on no display. */
    window: values.shown ? "shown" : "hidden",
    documents: Number(values.documents),
    pause_between_keys_ms: pause,
    ...(await run(goober, folders)),
    load_average: loadavg().map((n) => round(n, 2)),
  };
  const file = values.out ?? join(ROOT, "bench/results/search-app.json");
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
  console.log(file);
  for (const [key, most] of Object.entries(LIMITS)) {
    const value = (report as Record<string, unknown>)[key];
    const kept = typeof value === "number" && value <= most;
    console.log(`  ${kept ? "pass" : "MISS"}  ${key}  ${value}  <= ${most}`);
    if (!kept) process.exitCode = 1;
  }
} finally {
  await goober.end();
  rmSync(folders, { recursive: true, force: true });
}
