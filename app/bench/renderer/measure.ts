// The recorders. Each one measures what its name says; bench/shell/README.md
// says where every timestamp is taken and what is left out.

import { epoch, percentile, round, SMOOTH_FRAME_MS, sleep } from "../shared.ts";
import type { Pane } from "./pane.ts";

/** A longer gap between frames than this is a dropped frame. */
const DROPPED_MS = 25;

/** Runs `requestAnimationFrame` for as long as it lives, and moves a marker. */
export class FrameRecorder {
  readonly #starts: number[] = [];
  readonly #stamps: number[] = [];
  readonly #longTasks: number[] = [];
  readonly #observer: PerformanceObserver;
  #running = true;

  constructor(marker: HTMLElement, blockMs = 0) {
    this.#observer = new PerformanceObserver((list) => {
      for (const entry of list.getEntries())
        this.#longTasks.push(entry.duration);
    });
    this.#observer.observe({ type: "longtask" });
    const frame = (stamp: number) => {
      if (!this.#running) return;
      this.#starts.push(performance.now());
      this.#stamps.push(stamp);
      marker.style.transform = `translateX(${this.#starts.length % 200}px)`;
      if (blockMs > 0 && this.#starts.length % 10 === 0) block(blockMs);
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  }

  stop(): Record<string, unknown> {
    this.#running = false;
    this.#observer.disconnect();
    const frames = deltas(this.#stamps);
    const callbacks = deltas(this.#starts);
    const elapsed = frames.reduce((a, b) => a + b, 0);
    const dropped = frames.filter((ms) => ms > DROPPED_MS).length;
    return {
      frame_p50_ms: percentile(frames, 50),
      frame_p95_ms: percentile(frames, 95),
      frame_p99_ms: percentile(frames, 99),
      frame_max_ms: percentile(frames, 100),
      dropped_frame_pct: round((100 * dropped) / frames.length),
      frames_per_s: round((1000 * frames.length) / elapsed, 1),
      // The same, between the moments the callbacks really ran.
      frame_callback_p95_ms: percentile(callbacks, 95),
      frame_callback_p99_ms: percentile(callbacks, 99),
      frame_histogram_ms: histogram(frames),
      frame_samples: frames.length,
      long_tasks: this.#longTasks.length,
      long_task_max_ms: round(Math.max(0, ...this.#longTasks)),
      long_task_total_ms: round(this.#longTasks.reduce((a, b) => a + b, 0)),
    };
  }
}

/**
 * How long after a load the frames are smooth again: the end of the last whole
 * second whose p95 frame was too long, or that had no frame at all.
 */
export async function recovery(
  marker: HTMLElement,
  seconds: number,
): Promise<Record<string, unknown>> {
  const start = performance.now();
  const gaps: number[][] = Array.from({ length: seconds }, () => []);
  await new Promise<void>((resolve) => {
    let last = start;
    const frame = (stamp: number) => {
      gaps[Math.floor((stamp - start) / 1000)]?.push(stamp - last);
      last = stamp;
      marker.style.transform = `translateX(${Math.round(stamp) % 200}px)`;
      if (stamp - start < seconds * 1000) requestAnimationFrame(frame);
      else resolve();
    };
    requestAnimationFrame(frame);
  });
  const p95 = gaps.map((ms) => (ms.length > 0 ? percentile(ms, 95) : null));
  const rough = p95.map((ms) => ms === null || ms > SMOOTH_FRAME_MS);
  return {
    recovery_s: rough.lastIndexOf(true) + 1,
    recovery_frame_p95_by_second_ms: p95,
  };
}

const deltas = (times: number[]): number[] =>
  times.slice(1).map((time, i) => time - (times[i] as number));

/** Frame counts by whole milliseconds, so the shape can be looked at later. */
function histogram(values: number[]): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const value of values) {
    const bucket = Math.round(value);
    counts[bucket] = (counts[bucket] ?? 0) + 1;
  }
  return counts;
}

function block(ms: number): void {
  const until = performance.now() + ms;
  while (performance.now() < until);
}

/** The rate that frames really come at with nothing to do. */
export async function idleFrameRate(seconds: number): Promise<number> {
  const stamps: number[] = [];
  await new Promise<void>((resolve) => {
    const frame = (stamp: number) => {
      stamps.push(stamp);
      const elapsed = stamp - (stamps[0] as number);
      if (elapsed < seconds * 1000) requestAnimationFrame(frame);
      else resolve();
    };
    requestAnimationFrame(frame);
  });
  return round(1000 / percentile(deltas(stamps), 50), 1);
}

/**
 * Types one key at a time into a pane whose program prints it back, and waits
 * until that character is on screen.
 *
 * From: the `timeStamp` of the keydown event, set when the main process makes
 * the event. To: the start of the frame after the one that drew the character.
 */
export async function typeKeys(
  pane: Pane,
  count: number,
): Promise<Record<string, unknown>> {
  const painted: number[] = [];
  const parsed: number[] = [];
  const stampGaps: number[] = [];
  pane.term.focus();
  for (let i = 0; i < count; i++) {
    const char = String.fromCharCode(97 + (i % 26));
    const pressed = new Promise<number>((resolve, reject) => {
      window.addEventListener(
        "keydown",
        (event) => {
          if (event.isTrusted && event.key === char) resolve(event.timeStamp);
          else reject(new Error("a key was pressed that is not a test key"));
        },
        { capture: true, once: true },
      );
    });
    const echoed = new Promise<[number, number]>((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error(`no echo for key ${i}`)),
        5000,
      );
      pane.onParsed = (_bytes, at) => {
        // Look at the cell, so that other output cannot end the measurement.
        const { active } = pane.term.buffer;
        const line = active.getLine(active.baseY + active.cursorY);
        if (line?.getCell(active.cursorX - 1)?.getChars() !== char) return;
        pane.onParsed = () => {};
        clearTimeout(timer);
        pane.nextPaint(active.cursorY).then((paint) => resolve([at, paint]));
      };
    });

    const sent = await window.bench.key(char);
    const start = await pressed;
    const [parse, paint] = await echoed;
    stampGaps.push(performance.timeOrigin + start - sent);
    parsed.push(parse - start);
    painted.push(paint - start);
    // Uneven, so that keys do not stay in step with frames or with output.
    await sleep(20 + Math.random() * 60);
  }
  return {
    input_latency_p50_ms: percentile(painted, 50),
    input_latency_p95_ms: percentile(painted, 95),
    input_latency_max_ms: percentile(painted, 100),
    // Until xterm.js had parsed the echo, without waiting for a frame.
    input_to_parsed_p50_ms: percentile(parsed, 50),
    input_to_parsed_p95_ms: percentile(parsed, 95),
    // Main process clock against event clock. Near zero: nothing is missing.
    key_stamp_gap_p95_ms: percentile(stampGaps, 95),
    keystroke_samples: painted.length,
  };
}

/** Counts bytes when they were parsed. Starts when the program is let go. */
export async function flood(
  pane: Pane,
  megabytes: number,
): Promise<Record<string, unknown>> {
  let bytes = 0;
  let last = 0;
  pane.onParsed = (count, at) => {
    bytes += count;
    last = at;
  };
  const start = performance.now();
  await window.bench.start([pane.id]);
  await pane.ended;
  if (bytes < megabytes * 1e6) throw new Error(`only ${bytes} bytes came`);
  return {
    throughput_mb_s: round(bytes / 1e6 / ((last - start) / 1000), 2),
    flood_parsed_bytes: bytes,
    flood_s: round((last - start) / 1000),
  };
}

/**
 * Counts the WebGL contexts that are alive. Hooks the one function that makes
 * them, so contexts from any source are seen.
 */
export class ContextCounter {
  readonly #contexts: WeakRef<WebGL2RenderingContext>[] = [];
  max = 0;
  lost = 0;
  gpu = "";

  constructor() {
    const counter = this;
    const original = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (
      this: HTMLCanvasElement,
      type: string,
      ...rest: unknown[]
    ) {
      const context = original.call(this, type, ...(rest as []));
      if (type === "webgl2" && context) counter.#add(this, context as never);
      return context;
    } as typeof original;
  }

  #add(canvas: HTMLCanvasElement, context: WebGL2RenderingContext): void {
    if (this.#contexts.some((ref) => ref.deref() === context)) return;
    this.#contexts.push(new WeakRef(context));
    canvas.addEventListener("webglcontextlost", () => {
      this.lost += 1;
    });
    const info = context.getExtension("WEBGL_debug_renderer_info");
    if (info)
      this.gpu = String(context.getParameter(info.UNMASKED_RENDERER_WEBGL));
    this.max = Math.max(this.max, this.live());
  }

  live(): number {
    return this.#contexts
      .map((ref) => ref.deref())
      .filter((context) => context && !context.isContextLost()).length;
  }
}

/** Time since a wall-clock moment, for a time of this page's clock. */
export const since = (wallClock: number, at: number): number =>
  round(at + (epoch() - performance.now()) - wallClock);
