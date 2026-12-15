// The main process side of a benchmark: the only client of the engine, one
// message port per pane, and the guard that fails a run instead of reporting
// numbers from a window that was covered or out of focus.

import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { cpus, loadavg } from "node:os";
import { dirname } from "node:path";
import {
  app,
  type BrowserWindow,
  ipcMain,
  MessageChannelMain,
  powerMonitor,
  screen,
} from "electron";
import { colorReducer } from "./colors.ts";
import { EngineClient } from "./engine-client.ts";
import { MemoryWatch } from "./memory.ts";
import {
  API_METHODS,
  type BenchApi,
  ENDED,
  epoch,
  type FromPane,
  type RunPlan,
  round,
  type ScreenCells,
  sleep,
  type ToPane,
} from "./shared.ts";
import { createBenchWindow, ORIGIN, webPreferences } from "./window.ts";

/** Exit codes that the runner explains. */
const FAILED = 1;

const SETTLE_TIMEOUT_MS = 8000;

interface Stats {
  terminals: { terminal: number; input_bytes: number; ended: boolean }[];
}

export class BenchSession {
  readonly #plan: RunPlan;
  readonly #engine: EngineClient;
  #window: BrowserWindow;
  /** When the window that is showing now was asked for. */
  #opened_at: number;
  readonly #ready_at = epoch();
  #guarding = false;
  /** In front of every other app for the whole run, with the keyboard. */
  #focused = true;
  #done = false;
  /** The one key that a pane may send next. */
  #expectedKey: string | undefined;
  /** Bytes a pane tried to send that were not that key. */
  #unexpectedInput = 0;
  /** Input the engine must have counted for a terminal, and no more. */
  readonly #expectedInput = new Map<number, number>();
  #queryReplyBytes = 0;
  #keyStampedAt = 0;
  #memoryWatch: MemoryWatch | undefined;
  #memory: Record<string, unknown> = {};
  #firstReport: Record<string, unknown> | undefined;
  readonly #display: Electron.Display;
  readonly #environment: Record<string, unknown>;

  static async start(planFile: string): Promise<void> {
    const plan: RunPlan = JSON.parse(readFileSync(planFile, "utf8"));
    const engine = await EngineClient.connect(plan.socket, (err) => {
      throw err;
    });
    // Reading these takes time that would be added to the first paint. The
    // runner checks the input of the restart scenario itself.
    const before = plan.restart
      ? { terminals: [] }
      : await engine.request<Stats>("stats");
    new BenchSession(plan, engine, before);
  }

  private constructor(plan: RunPlan, engine: EngineClient, before: Stats) {
    this.#plan = plan;
    this.#engine = engine;
    for (const t of before.terminals)
      this.#expectedInput.set(t.terminal, t.input_bytes);
    const primary = screen.getPrimaryDisplay();
    const other = screen.getAllDisplays().find((d) => d.id !== primary.id);
    this.#display = (plan.background && other) || primary;
    this.#environment = environment(this.#display);

    const api = this.#api();
    for (const name of API_METHODS) {
      ipcMain.handle(`bench:${name}`, (event, ...args) => {
        if (
          event.sender !== this.#window.webContents ||
          !event.senderFrame?.url.startsWith(`${ORIGIN}/`)
        )
          throw new Error("unexpected sender");
        return (api[name] as (...args: unknown[]) => Promise<unknown>)(...args);
      });
    }
    powerMonitor.on("lock-screen", () => this.#lost("the screen was locked"));
    powerMonitor.on("suspend", () => this.#lost("the computer went to sleep"));
    this.#opened_at = plan.launched_at;
    this.#window = this.#open();
  }

  #open(): BrowserWindow {
    const { background, scenario } = this.#plan;
    const window = createBenchWindow(this.#display.workArea, {
      title: `Goober benchmark: ${scenario.name} (do not touch)`,
      background,
    });
    window.on("blur", () => {
      this.#focused = false;
    });
    window.on("hide", () => this.#lost("the window was hidden or covered"));
    window.on("minimize", () => this.#lost("the window was minimized"));
    window.on("closed", () => this.#lost("the window was closed"));
    window.webContents.on("render-process-gone", (_event, details) =>
      this.#fail(`the renderer ended: ${details.reason}`),
    );
    window.webContents.on("console-message", (event) =>
      console.error(`renderer: ${event.message}`),
    );
    this.#checkSettings(window);
    window.loadURL(`${ORIGIN}/index.html`);
    return window;
  }

  /** The window must really have the settings that the test asserts. */
  #checkSettings(window: BrowserWindow): void {
    const contents = window.webContents as Electron.WebContents & {
      getLastWebPreferences(): Record<string, unknown>;
    };
    const used = {
      ...contents.getLastWebPreferences(),
      backgroundThrottling: contents.getBackgroundThrottling(),
    } as Record<string, unknown>;
    for (const [name, value] of Object.entries(webPreferences))
      if (used[name] !== value) throw new Error(`${name} is not ${value}`);
  }

  #lost(what: string): void {
    if (this.#guarding)
      this.#fail(`${what} during the run, so its numbers mean nothing`);
  }

  #fail(reason: string): void {
    if (this.#done) return;
    this.#done = true;
    console.error(`bench: FAILED: ${reason}`);
    app.exit(FAILED);
  }

  #api(): BenchApi {
    const engine = this.#engine;
    const { perturb, variant } = this.#plan;
    return {
      plan: async () => this.#plan,

      spawn: async (program) => {
        const { terminal } = await engine.request<{ terminal: number }>(
          "spawn",
          { program, cols: 120, rows: 40 },
        );
        this.#expectedInput.set(terminal, 0);
        return terminal;
      },

      open: async (terminal) => {
        if (perturb?.attach_delay_ms) await sleep(perturb.attach_delay_ms);
        const recolor = variant?.few_colors ? colorReducer() : undefined;
        const { port1, port2 } = new MessageChannelMain();
        this.#window.webContents.postMessage("pane", terminal, [port2]);
        const send = (message: ToPane) => port1.postMessage(message);
        port1.on("message", ({ data }) =>
          this.#fromPane(terminal, data as FromPane),
        );
        port1.start();
        await engine.attach(terminal, {
          attached: ({ cols, rows, snapshot_bytes }) =>
            send({ cols, rows, snapshot_bytes }),
          // Copied, because the whole buffer behind a view would be sent.
          output: (bytes) => {
            const copy = new Uint8Array(bytes);
            recolor?.(copy);
            send(copy);
          },
          ended: () => send(ENDED),
        });
      },

      screen: (terminal) => engine.request<ScreenCells>("screen", { terminal }),

      settle: async () => {
        const window = this.#window;
        for (let waited = 0; !window.isVisible(); waited += 50) {
          if (waited >= SETTLE_TIMEOUT_MS)
            return this.#fail("the window did not appear");
          await sleep(50);
        }
        this.#focused &&= window.isFocused();
        this.#guarding = true;
        if (perturb?.hide_window)
          setTimeout(
            () => window.hide(),
            this.#plan.scenario.load_seconds * 500,
          );
      },

      start: async (terminals) => {
        for (const terminal of terminals) await this.#input(terminal, "\r");
      },

      printQueries: async (terminal, queries) => {
        await engine.request("input", { terminal, data: queries });
        await sleep(500);
        const counted = await this.#engineInput(terminal);
        const before = this.#expectedInput.get(terminal) ?? 0;
        this.#queryReplyBytes = counted - before - Buffer.byteLength(queries);
        this.#expectedInput.set(terminal, counted);
      },

      key: async (char) => {
        this.#expectedKey = char;
        this.#keyStampedAt = epoch();
        const contents = this.#window.webContents;
        contents.sendInputEvent({ type: "keyDown", keyCode: char });
        contents.sendInputEvent({ type: "char", keyCode: char });
        contents.sendInputEvent({ type: "keyUp", keyCode: char });
        return this.#keyStampedAt;
      },

      watchMemory: async () => {
        this.#memoryWatch = new MemoryWatch();
      },

      memory: async () => {
        this.#memory = this.#memoryWatch?.stop(dirname(this.#plan.out)) ?? {};
      },

      finish: (report) => this.#finish(report),
      fail: async (reason) => this.#fail(reason),
    };
  }

  /** The only way for input to reach the engine from this app. */
  async #input(terminal: number, data: string): Promise<void> {
    const before = this.#expectedInput.get(terminal) ?? 0;
    this.#expectedInput.set(terminal, before + Buffer.byteLength(data));
    await this.#engine.request("input", { terminal, data });
  }

  #fromPane(terminal: number, message: FromPane): void {
    if ("credit" in message) {
      this.#engine.credit(terminal, message.credit);
      return;
    }
    if (message.input !== this.#expectedKey) {
      // Counted, never logged: it could be something the user typed.
      this.#unexpectedInput += Buffer.byteLength(message.input);
      return;
    }
    this.#expectedKey = undefined;
    const delay = this.#plan.perturb?.key_delay_ms;
    if (delay) setTimeout(() => this.#input(terminal, message.input), delay);
    else void this.#input(terminal, message.input);
  }

  /** Compares what the engine counted with what this app meant to send. */
  async #wrongInput(): Promise<string | undefined> {
    const { terminals } = await this.#engine.request<Stats>("stats");
    const wrong = terminals.find(
      (t) => t.input_bytes !== this.#expectedInput.get(t.terminal),
    );
    return (
      wrong &&
      `terminal ${wrong.terminal} got ${wrong.input_bytes} bytes of input, ` +
        `not ${this.#expectedInput.get(wrong.terminal)}`
    );
  }

  async #engineInput(terminal: number): Promise<number> {
    const { terminals } = await this.#engine.request<Stats>("stats");
    return terminals.find((t) => t.terminal === terminal)?.input_bytes ?? -1;
  }

  async #finish(report: Record<string, unknown>): Promise<void> {
    if (this.#done) return;
    if (this.#unexpectedInput > 0)
      return this.#fail(
        `${this.#unexpectedInput} bytes of input were not test keystrokes. ` +
          "Either someone typed, or xterm.js answered a query",
      );
    if (!this.#plan.restart) {
      const wrong = await this.#wrongInput();
      if (wrong) return this.#fail(wrong);
    }

    if (this.#plan.restart && !this.#firstReport) {
      this.#firstReport = {
        ...report,
        opened_at: this.#opened_at,
        ready_at: this.#ready_at,
      };
      this.#guarding = false;
      this.#window.destroy();
      this.#opened_at = epoch();
      this.#window = this.#open();
      return;
    }

    this.#done = true;
    const common = {
      ...this.#environment,
      load_average_end: loadavg().map((n) => round(n, 2)),
      perturb: this.#plan.perturb,
      variant: this.#plan.variant,
      focused: this.#focused,
      unexpected_input_bytes: 0,
      engine_query_reply_bytes: this.#queryReplyBytes,
      pids: app.getAppMetrics().map((m) => m.pid),
    };
    const result = this.#firstReport
      ? {
          ...common,
          relaunch: this.#firstReport,
          reopen: { ...report, opened_at: this.#opened_at },
        }
      : { ...common, ...report, ...this.#memory };
    writeFileSync(`${this.#plan.out}.tmp`, JSON.stringify(result));
    renameSync(`${this.#plan.out}.tmp`, this.#plan.out);
    // The restart scenario kills the app here. Otherwise it is over.
    if (!this.#plan.restart) app.exit(0);
  }
}

function environment(display: Electron.Display): Record<string, unknown> {
  return {
    display_hz: display.displayFrequency,
    display_scale: display.scaleFactor,
    window_px: [
      display.workArea.width * display.scaleFactor,
      display.workArea.height * display.scaleFactor,
    ],
    electron: process.versions.electron,
    chrome: process.versions.chrome,
    cpu: cpus()[0]?.model,
    cpu_count: cpus().length,
    load_average_start: loadavg().map((n) => round(n, 2)),
    on_battery: powerMonitor.isOnBatteryPower(),
    thermal_state: powerMonitor.getCurrentThermalState(),
  };
}
