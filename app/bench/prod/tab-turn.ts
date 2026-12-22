// How long it takes to turn to another tab and to another session, in the built
// app: `pnpm -C app bench:tab-turn [--shown] [--times 30] [--out FILE]`.
//
// A session with a long conversation and 30 threads, each of them in a tab of
// its own, beside another session as long. From the click until the page is drawn
// with what the tab shows. The aim is 100 ms, and the report says whether it was
// reached. It is not checked here: a number says something about the machine too.

import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { cpus, loadavg } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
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
const { Desk, paneOf, tabOf } = await import("../../e2e/desk.ts");
const { tempDir } = await import(
  "../../src/main/engine/testing/stub-engine.ts"
);

const ROOT = resolve(import.meta.dirname, "../../..");
const { values } = parseArgs({
  options: {
    /** In front of everything, without taking the keyboard. */
    shown: { type: "boolean", default: false },
    times: { type: "string", default: "30" },
    out: { type: "string" },
  },
});
const times = Number(values.times);

const AIM_MS = 100;
const THREADS = 30;
/** Questions with their answers, in each session and in each thread. */
const IN_SESSION = 100;
const IN_THREAD = 8;

const ANSWER =
  "The token stays with the provider, and we keep its last four digits. `refund()` takes the id of the payment.\n\n- One for each day\n- One for each order\n\n";

type Ws = InstanceType<typeof Workspace>;

async function talk(
  ws: Ws,
  session_id: string,
  count: number,
  thread_id?: string,
): Promise<string> {
  const where = { session_id, ...(thread_id && { thread_id }) };
  for (let at = 1; at <= count; at++) {
    await ws.script([{ text: [ANSWER.repeat(3)] }]);
    const text = `Question ${at}: what do we keep of a card?`;
    await ws.call("session.send_message", { ...where, text });
    await ws.quiet(session_id, thread_id);
  }
  const { messages } = await ws.quiet(session_id, thread_id);
  return messages.at(-1)?.id as string;
}

/**
 * From the click on something to the first picture with what it leads to: this
 * heading, a conversation with something in it, and nothing else in its place.
 */
const turned = (ws: Ws, click: string, heading: string): Promise<number> =>
  ws.page.evaluate(
    async ([click, heading]) => {
      const target = [...document.querySelectorAll(click)].find((each) =>
        (each.getAttribute("aria-label") ?? each.textContent)?.startsWith(
          heading,
        ),
      );
      if (!(target instanceof HTMLElement)) throw new Error(`no ${heading}`);
      const isThere = () =>
        [...document.querySelectorAll(".thread-header h2, main h1")].some(
          (each) => each.textContent?.trim() === heading,
        ) && document.querySelector(".log .message") !== null;
      const start = performance.now();
      target.click();
      for (;;) {
        await new Promise(requestAnimationFrame);
        if (!isThere()) {
          if (performance.now() - start > 20_000)
            throw new Error(`${heading} never came`);
          continue;
        }
        // The next task comes after the page is drawn.
        await new Promise((resolve) => {
          const { port1, port2 } = new MessageChannel();
          port1.onmessage = resolve;
          port2.postMessage(undefined);
        });
        return performance.now() - start;
      }
    },
    [click, heading] as const,
  );

const summary = (name: string, all: readonly number[]) => ({
  [`${name}_ms_median`]: round(percentile(all, 50), 1),
  [`${name}_ms_p95`]: round(percentile(all, 95), 1),
  [`${name}_ms_most`]: round(Math.max(...all), 1),
});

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
  const { session, project } = await ws.answered("Payment step");
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Receipts",
  });
  const last = await talk(ws, session, IN_SESSION);
  await talk(ws, other, IN_SESSION);
  const threads: string[] = [];
  for (let at = 1; at <= THREADS; at++) {
    const { id } = await ws.call("thread.fork", {
      session_id: session,
      at_message_id: last,
      title: `Topic ${at}`,
    });
    await talk(ws, session, IN_THREAD, id);
    threads.push(id);
  }
  const desk = new Desk(ws, project, session);
  await desk.show();
  await desk.arrange(
    paneOf(
      tabOf("session", session),
      ...threads.map((id) => tabOf("thread", id)),
    ),
  );
  await sleep(1_000);

  // A tab that nobody has looked at yet has to ask the engine.
  const [first, again, sessions]: [number[], number[], number[]] = [[], [], []];
  const shown = Math.min(THREADS, 20);
  const tab = '[role="tab"]';
  for (let at = 1; at <= shown; at++) {
    first.push(await turned(ws, tab, `Topic ${at}`));
    await sleep(100);
  }
  for (let at = 0; at < times; at++) {
    again.push(await turned(ws, tab, `Topic ${((at * 7) % shown) + 1}`));
    await sleep(100);
  }
  for (let at = 0; at < times; at++) {
    // Each comes back with its long conversation, not with one of the threads.
    if (at === 0) await turned(ws, tab, "Payment step");
    const name = at % 2 === 0 ? "Receipts" : "Payment step";
    sessions.push(await turned(ws, ".tree-session", name));
    await sleep(100);
  }
  const mounted = await ws.page.evaluate(
    () => document.querySelectorAll(".log").length,
  );
  const display = await goober.app.evaluate(({ screen, powerMonitor }) => ({
    display_hz: screen.getPrimaryDisplay().displayFrequency,
    display_scale: screen.getPrimaryDisplay().scaleFactor,
    on_battery: powerMonitor.isOnBatteryPower(),
    electron: process.versions.electron,
    chrome: process.versions.chrome,
  }));
  return {
    ...summary("tab_first", first),
    ...summary("tab_again", again),
    ...summary("session", sessions),
    aim_ms: AIM_MS,
    tabs_within_aim: percentile([...first, ...again], 95) <= AIM_MS,
    sessions_within_aim: percentile(sessions, 95) <= AIM_MS,
    conversations_mounted: mounted,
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
    scenario: "tab-turn",
    measured_at: new Date().toISOString(),
    cpu: cpus()[0]?.model,
    /** A hidden window is drawn like any other, but on no display. */
    window: values.shown ? "shown" : "hidden",
    times,
    threads: THREADS,
    ...(await run(goober, folders)),
    load_average: loadavg().map((n) => round(n, 2)),
  };
  const file = values.out ?? join(ROOT, "bench/results/tab-turn.json");
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
  console.log(file);
  console.log(JSON.stringify(report, null, 2));
} finally {
  await goober.end();
  rmSync(folders, { recursive: true, force: true });
}
