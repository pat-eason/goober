// Runs one scenario and reports. The order is fixed: mount, flood, then start
// the streams and measure frames, memory and typing under that load.

import type { BenchApi, Fixture, RunPlan } from "../shared.ts";
import { epoch, round, sleep } from "../shared.ts";
import {
  ContextCounter,
  FrameRecorder,
  flood,
  idleFrameRate,
  since,
  typeKeys,
} from "./measure.ts";
import {
  countDifferences,
  difference,
  Pane,
  QUERIES,
  QUERY_COUNT,
} from "./pane.ts";

declare global {
  interface Window {
    bench: BenchApi;
  }
}

const MAX_PANES = 8;
const { bench } = window;
const contexts = new ContextCounter();

const byId = (id: string) => document.getElementById(id) as HTMLElement;
const marker = byId("marker");
const ports = new Map<number, (port: MessagePort) => void>();
const panes: Pane[] = [];

window.addEventListener("message", (event) => {
  const { pane } = event.data as { pane?: number };
  const [port] = event.ports;
  if (event.source !== window || pane === undefined || !port) return;
  ports.get(pane)?.(port);
});

/** The size at which 120 by 40 cells fit a quarter by a half of the window. */
function fontSize(): number {
  const { clientWidth, clientHeight } = byId("panes");
  // Menlo is 0.602 em wide, and xterm.js lines are about 1.17 em high.
  const size = Math.min(
    (clientWidth / 4 - 20) / (120 * 0.602),
    (clientHeight / 2 - 8) / (40 * 1.17),
  );
  return Math.max(4, Math.floor(size * 2) / 2);
}

async function mount(plan: RunPlan, terminal: number): Promise<Pane> {
  if (panes.length === MAX_PANES) throw new Error("too many visible panes");
  const place = document.createElement("div");
  byId("panes").append(place);
  const port = new Promise<MessagePort>((resolve) =>
    ports.set(terminal, resolve),
  );
  const opened = bench.open(terminal);
  const pane = new Pane(
    terminal,
    await port,
    place,
    fontSize(),
    plan.perturb?.credit_delay_ms ?? 0,
    plan.variant ?? {},
  );
  panes.push(pane);
  await opened;
  return pane;
}

const upTo = (n: number) => Array.from({ length: n }, (_, i) => i);

async function measure(plan: RunPlan): Promise<Record<string, unknown>> {
  const { scenario, perturb } = plan;
  await bench.settle();
  const report: Record<string, unknown> = {};

  const ballast = new Uint8Array((perturb?.ballast_mb ?? 0) * 1e6).fill(1);
  await Promise.all(upTo(scenario.panes).map((id) => mount(plan, id)));

  let echo: Pane | undefined;
  if (scenario.keystrokes > 0) {
    echo = await mount(plan, await bench.spawn(["echo"]));
    await echo.firstPaint;
    await bench.printQueries(echo.id, QUERIES);
    // They came as live output, so this view saw them and kept quiet.
    if (echo.swallowed < QUERY_COUNT)
      throw new Error(`only ${echo.swallowed} queries reached the view`);
    report.queries_swallowed = echo.swallowed;
  }

  let flooded: Pane | undefined;
  if (scenario.flood_mb > 0) {
    const program = ["--wait", "flood", `--mb=${scenario.flood_mb}`];
    flooded = await mount(plan, await bench.spawn(program));
  }
  report.idle_frame_hz = await idleFrameRate(1);

  if (flooded) {
    const frames = new FrameRecorder(marker, perturb?.block_frame_ms);
    Object.assign(report, await flood(flooded, scenario.flood_mb));
    for (const [key, value] of Object.entries(frames.stop()))
      report[`flood_${key}`] = value;
    // Every byte arrived and was understood the same way.
    report.flood_screen_diff_cells = plan.variant?.few_colors
      ? null
      : await difference(flooded);
  }

  if (scenario.load_seconds > 0) {
    await bench.start(upTo(scenario.engine.active));
    await sleep(2000); // Let the streams and the glyph caches settle.
    let parsed = 0;
    for (const pane of panes)
      pane.onParsed = (bytes) => {
        parsed += bytes;
      };
    await bench.watchMemory();
    const started = performance.now();
    const frames = new FrameRecorder(marker, perturb?.block_frame_ms);
    const loaded = sleep(scenario.load_seconds * 1000);
    if (echo) Object.assign(report, await typeKeys(echo, scenario.keystrokes));
    await loaded;
    Object.assign(report, frames.stop());
    // What the panes were given to show, to prove the load was there.
    report.parsed_mb_per_s = round(
      parsed / 1e6 / ((performance.now() - started) / 1000),
      2,
    );
    await bench.memory();
  }

  return {
    ...report,
    panes: panes.length,
    font_size_px: fontSize(),
    device_pixel_ratio: devicePixelRatio,
    webgl_contexts_max: contexts.max,
    webgl_contexts_live: contexts.live(),
    webgl_contexts_lost: contexts.lost,
    gpu: contexts.gpu,
    ballast_bytes: ballast.length,
  };
}

async function restart(
  plan: RunPlan,
  fixtures: Fixture[],
  alterCell: boolean,
): Promise<Record<string, unknown>> {
  // Nothing may delay the first paint, so the guard starts after it.
  const ids = [
    ...fixtures.map((f) => f.terminal),
    ...upTo(plan.scenario.panes),
  ];
  const script_at = epoch();
  await Promise.all(ids.map((id) => mount(plan, id)));
  const attached_at = epoch();
  const paints = await Promise.all(panes.map((pane) => pane.firstPaint));
  await bench.settle();

  const differences: Record<string, number> = {};
  const altered: Record<string, number> = {};
  for (const { name, terminal } of fixtures) {
    const pane = panes.find((p) => p.id === terminal) as Pane;
    differences[name] = await difference(pane);
    if (alterCell) altered[name] = await afterChange(pane);
  }
  return {
    first_paint_at: since(0, Math.min(...paints)),
    all_paint_at: since(0, Math.max(...paints)),
    // Where the time went, in wall-clock times.
    steps: { page_at: performance.timeOrigin, script_at, attached_at },
    screen_diff_cells: differences,
    altered_diff_cells: alterCell ? altered : null,
    webgl_contexts_max: contexts.max,
    webgl_contexts_lost: contexts.lost,
  };
}

/**
 * Change one cell in the view only: the comparison has to find exactly one.
 * Again if the program repainted in between, which also undoes the change.
 */
async function afterChange(pane: Pane): Promise<number> {
  let count = 0;
  for (let attempt = 0; attempt < 10 && count !== 1; attempt++) {
    const engine = await bench.screen(pane.id);
    await new Promise<void>((resolve) =>
      pane.term.write("\x1b7\x1b[?6l\x1b[3;7H\x1b[0;3;9mZ\x1b8", resolve),
    );
    count = countDifferences(pane, engine);
  }
  return count;
}

/** xterm.js draws in callbacks, so what it throws reaches nobody else. */
const errors: string[] = [];
window.addEventListener("error", ({ error }) => {
  const { message, stack } = error as Error;
  if (errors.length === 0) console.error(stack);
  errors.push(message);
});

async function main(): Promise<void> {
  const reason = "the window was covered or hidden";
  // A new window may start out hidden. Once seen, it has to stay visible.
  let seen = false;
  await new Promise<void>((resolve) => {
    const look = () => {
      if (document.visibilityState === "visible") {
        seen = true;
        resolve();
      } else if (seen) {
        void bench.fail(reason);
      }
    };
    document.addEventListener("visibilitychange", look);
    look();
  });

  const plan = await bench.plan();
  const report = plan.restart
    ? await restart(plan, plan.restart.fixtures, plan.restart.alter_cell)
    : await measure(plan);
  await bench.finish({
    ...report,
    renderer_errors: errors.length,
    renderer_error_first: errors[0] ?? null,
  });
}

main().catch((err: Error) => bench.fail(err.message));
