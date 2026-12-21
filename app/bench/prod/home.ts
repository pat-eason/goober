// What the moving picture of the home screen costs, in the built app:
// `pnpm -C app bench:home [--shown] [--seconds 60] [--out FILE]`.
//
// The processor time of the page and of the GPU process, while the picture moves
// and after the setting has stopped it. The report goes to
// bench/results/home-picture.json, and the command fails when a number is over
// its limit. See "The picture of the home screen" in bench/shell/README.md.

import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { cpus, loadavg } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import type { Goober } from "../../e2e/goober.ts";
import { round, sleep } from "../shared.ts";

// The generated types name each other with .js, as a bundler wants it. Node
// alone looks for exactly that file.
registerHooks({
  resolve(name, context, next) {
    const generated = context.parentURL?.includes("/packages/protocol/src/");
    return next(generated ? name.replace(/\.js$/, ".ts") : name, context);
  },
});
const { Goober: App, TEST_ENGINE } = await import("../../e2e/goober.ts");
const { default: setup } = await import("../../e2e/setup.ts");
const { Workspace } = await import("../../e2e/workspace.ts");
const { tempDir } = await import(
  "../../src/main/engine/testing/stub-engine.ts"
);

const ROOT = resolve(import.meta.dirname, "../../..");
/** Percent of one processor core. */
const LIMITS = { moving_cpu_pct: 3, stopped_cpu_pct: 0.5 };

const { values } = parseArgs({
  options: {
    /** In front of everything, without taking the keyboard. */
    shown: { type: "boolean", default: false },
    seconds: { type: "string", default: "60" },
    out: { type: "string" },
  },
});
const seconds = Number(values.seconds);

/** Seconds of processor time so far, of the two that have to do with it. */
const spent = (goober: Goober): Promise<Record<string, number>> =>
  goober.app.evaluate(({ app }) =>
    Object.fromEntries(
      app
        .getAppMetrics()
        .filter(({ type }) => type === "Tab" || type === "GPU")
        .map(({ type, cpu }) => [type, cpu.cumulativeCPUUsage ?? Number.NaN]),
    ),
  );

const draws = (goober: Goober): Promise<number> =>
  goober.page.evaluate(() => (window as unknown as { draws: number }).draws);

async function measure(goober: Goober, name: string) {
  // What the change itself costs is not what it costs from then on.
  await sleep(5000);
  const [drawn, before, start] = [
    await draws(goober),
    await spent(goober),
    performance.now(),
  ];
  await sleep(seconds * 1000);
  const [after, passed] = [
    await spent(goober),
    (performance.now() - start) / 1000,
  ];
  const share = (type: string) =>
    (100 * ((after[type] ?? Number.NaN) - (before[type] ?? Number.NaN))) /
    passed;
  return {
    [`${name}_cpu_pct`]: round(share("Tab") + share("GPU"), 2),
    [`${name}_page_cpu_pct`]: round(share("Tab"), 2),
    [`${name}_gpu_cpu_pct`]: round(share("GPU"), 2),
    [`${name}_draws_per_s`]: round(((await draws(goober)) - drawn) / passed, 1),
  };
}

async function run(goober: Goober, folders: string) {
  await goober.launch({
    engine: TEST_ENGINE,
    env: values.shown ? { GOOBER_WINDOW: "inactive" } : {},
  });
  await goober.connected();
  const ws = new Workspace(goober, folders);
  const { project: project_id } = await ws.talk();
  for (const title of ["Tax rounding", "Empty cart", "Slow first load"])
    await ws.call("session.create", { project_id, title });
  await goober.app.evaluate(({ BrowserWindow }, shown) => {
    const [window] = BrowserWindow.getAllWindows();
    window?.setContentSize(1440, 900);
    if (!shown) return;
    window?.setTitle("Goober benchmark (do not touch)");
    window?.setAlwaysOnTop(true);
    window?.showInactive();
  }, values.shown);
  await goober.page.evaluate(() => {
    // Every picture begins with an empty canvas.
    const canvas = CanvasRenderingContext2D.prototype;
    const { clearRect } = canvas;
    const count = Object.assign(window, { draws: 0 });
    canvas.clearRect = function (...box) {
      count.draws += 1;
      clearRect.apply(this, box);
    };
  });
  // Another screen in between, so that this one has the sessions.
  await ws.open("agents");
  await ws.open("home");
  await goober.page.waitForSelector('.home-picture[data-moves="true"]');
  const moving = await measure(goober, "moving");
  await ws.call("settings.set", { key: "look.home_animate", value: false });
  await goober.page.waitForSelector('.home-picture[data-moves="false"]');
  const stopped = await measure(goober, "stopped");
  const display = await goober.app.evaluate(({ screen, powerMonitor }) => ({
    display_hz: screen.getPrimaryDisplay().displayFrequency,
    display_scale: screen.getPrimaryDisplay().scaleFactor,
    on_battery: powerMonitor.isOnBatteryPower(),
    electron: process.versions.electron,
    chrome: process.versions.chrome,
  }));
  return { ...moving, ...stopped, ...display };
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
    scenario: "home-picture",
    measured_at: new Date().toISOString(),
    cpu: cpus()[0]?.model,
    /** A hidden window is drawn like any other, but on no display. */
    window: values.shown ? "shown" : "hidden",
    seconds,
    ...(await run(goober, folders)),
    load_average: loadavg().map((n) => round(n, 2)),
  };
  const file = values.out ?? join(ROOT, "bench/results/home-picture.json");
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
