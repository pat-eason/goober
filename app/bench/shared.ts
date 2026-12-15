// Types shared by the bench runner, the main process and the renderer.

/** One file in bench/shell/scenarios. The runner adds the run-time fields. */
export interface Scenario {
  name: string;
  engine: {
    sessions: number;
    active: number;
    bytes_per_sec: number;
    /** Of everything the sessions print. 512 fixed ones unless it says so. */
    colors?: "512" | "random";
  };
  /** Panes that show terminals 0 to n-1 of the engine, the streaming ones first. */
  panes: number;
  /** Flood one more pane with this much text, before any stream starts. */
  flood_mb: number;
  /** Seconds of streaming during which frames and memory are measured. */
  load_seconds: number;
  /** Keys typed into one more pane while the streams run. */
  keystrokes: number;
  /** Kill and relaunch the app this many times. Run by the runner. */
  cycles: number;
  /**
   * Afterwards, stop the streams, watch the frames for this long, and check
   * that every pane still shows what the engine has. Also follows the
   * `footprint` of the app during the load.
   */
  recovery_seconds?: number;
}

/** The longest p95 frame that counts as smooth (B3 and B4). */
export const SMOOTH_FRAME_MS = 18;

/**
 * Deliberate slow-downs, used by bench/shell/calibrate.ts to prove that each
 * number moves. A result made with any of these says so and is not a result.
 */
export interface Perturb {
  /** Block the renderer's main thread this long in every tenth frame. */
  block_frame_ms?: number;
  /** Hold every keystroke back in the main process. */
  key_delay_ms?: number;
  /** Hold back credit, so the engine has to wait for the view. */
  credit_delay_ms?: number;
  /** Allocate and fill this much memory in the renderer. */
  ballast_mb?: number;
  /** Wait before attaching to the first terminal. */
  attach_delay_ms?: number;
  /** Hide the window in the middle of the load. The run must fail. */
  hide_window?: boolean;
}

/**
 * Changes to what is measured, to find out why a number is what it is. A
 * report names the ones it was made with and does not count for a threshold.
 */
export interface Variant {
  /** Give all output to xterm.js as it is, however many colours it has. */
  no_guard?: boolean;
  /** Draw with the DOM instead of WebGL. */
  dom?: boolean;
  /** Characters as large as one would read them. Panes are then cut off. */
  font_size?: number;
}

export interface Fixture {
  name: string;
  terminal: number;
}

/** What the runner hands to the app, as a file. */
export interface RunPlan {
  scenario: Scenario;
  socket: string;
  out: string;
  perturb: Perturb | null;
  variant: Variant | null;
  /**
   * Leave the keyboard to the user: never take focus, and use a second display
   * if there is one. For development; the report says `focused: false`.
   */
  background: boolean;
  /** Wall-clock time just before the app was started, in ms. */
  launched_at: number;
  /** Set for one cycle of the restart scenario. */
  restart: { fixtures: Fixture[]; alter_cell: boolean } | null;
}

export const ENDED = "ended";

/** Main to renderer, on a pane's port. Terminal output is a bare Uint8Array. */
export type ToPane = Attached | typeof ENDED | Uint8Array<ArrayBuffer>;

export interface Attached {
  cols: number;
  rows: number;
  snapshot_bytes: number;
}

/** Renderer to main, on a pane's port. */
export type FromPane = { credit: number } | { input: string };

/** `[text, foreground, background, attributes]`, as in bench/README.md. */
export type Cell = [
  string,
  number | string | null,
  number | string | null,
  number,
];

export interface ScreenCells {
  cols: number;
  rows: number;
  cursor: { row: number; col: number };
  cells: Cell[][];
}

/** Everything the renderer may ask of the main process. */
export interface BenchApi {
  plan(): Promise<RunPlan>;
  /** Spawn a load generator and return its terminal id. */
  spawn(program: string[]): Promise<number>;
  /** Attach to a terminal. Its port arrives as a window message. */
  open(terminal: number): Promise<void>;
  screen(terminal: number): Promise<ScreenCells>;
  /** Wait for a window that is visible and in front, then guard it. */
  settle(): Promise<void>;
  /** Send a carriage return to terminals that wait for one. */
  start(terminals: number[]): Promise<void>;
  /** Have a program print terminal queries as live output. */
  printQueries(terminal: number, queries: string): Promise<void>;
  /** Press and release one key. Returns the wall-clock time just before. */
  key(char: string): Promise<number>;
  /** With `footprints`, also read those every 10 seconds. Not for timing. */
  watchMemory(footprints: boolean): Promise<void>;
  memory(): Promise<void>;
  finish(report: Record<string, unknown>): Promise<void>;
  fail(reason: string): Promise<void>;
}

export const API_METHODS = [
  "plan",
  "spawn",
  "open",
  "screen",
  "settle",
  "start",
  "printQueries",
  "key",
  "watchMemory",
  "memory",
  "finish",
  "fail",
] as const satisfies readonly (keyof BenchApi)[];

/** Sorts a copy. `p` is 0 to 100; the nearest-rank method, so no made-up values. */
export function percentile(values: readonly number[], p: number): number {
  if (values.length === 0) throw new Error("no samples");
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.max(1, Math.ceil((p / 100) * sorted.length));
  return round(sorted[rank - 1] as number);
}

export const round = (value: number, digits = 3): number =>
  Number(value.toFixed(digits));

export const sleep = (ms: number): Promise<void> =>
  new Promise((resolve) => setTimeout(resolve, ms));

/** Wall-clock milliseconds with sub-millisecond digits, in any process. */
export const epoch = (): number => performance.timeOrigin + performance.now();
