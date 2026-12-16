// The app's link to the engine: finds it, starts it if there is none, and keeps
// connecting for as long as the app runs.

import type { Method, Outcome, Response } from "@goober/protocol";
import {
  type AppErrorCode,
  appError,
  type Cause,
  type EngineStatus,
} from "../../preload/api.ts";
import { type Address, ConnectError, Connection } from "./connection.ts";
import { diagnose } from "./diagnose.ts";
import { Follower } from "./follower.ts";
import { decodeJson, encodeJson, FrameError } from "./frames.ts";
import type { Outlet } from "./outlet.ts";
import { lockPath, readRunDir } from "./run-dir.ts";
import type { Started } from "./start.ts";
import { Terminals } from "./terminals.ts";

/** Requests that may wait for an answer. The engine runs 64 at once. */
export const MAX_OPEN_REQUESTS = 256;

/** Bytes of requests that may wait for the engine to take them. */
const MAX_UNSENT = 16 * 1024 * 1024;

/** How often a token is read again before it counts as refused. */
const TOKEN_ATTEMPTS = 3;

export interface Timing {
  /** The first pause before connecting again. Each is twice the last. */
  firstPause: number;
  longestPause: number;
  /** A link that lasted this long was a good one, so the pauses start over. */
  steady: number;
  /** For an answer to the handshake, and for the last bytes when quitting. */
  patience: number;
}

const TIMING: Timing = {
  firstPause: 100,
  longestPause: 5_000,
  steady: 10_000,
  patience: 10_000,
};

/** Quitting does not wait longer than this for the engine to take the rest. */
const GOODBYE = 1_000;

export interface LinkOptions {
  dataDir: string;
  startEngine: () => Promise<Started>;
  diagnose?: (lock: string) => Promise<Cause>;
  log: (line: string) => void;
  timing?: Partial<Timing>;
}

interface Waiting {
  control: Connection;
  settle: (outcome: Outcome) => void;
}

export class Link {
  readonly #options: LinkOptions;
  readonly #timing: Timing;
  readonly #listeners = new Set<(status: EngineStatus) => void>();
  readonly #waiting = new Map<number, Waiting>();
  readonly #followers = new Set<Follower>();
  readonly #terminals = new Terminals();
  /** Ends every pause and every wait for a connection. */
  readonly #closing = new AbortController();
  #status: EngineStatus = { state: "connecting" };
  #control: Connection | undefined;
  #address = Promise.withResolvers<Address>();
  /**
   * Counts on across connections. So an answer that belongs to an old
   * connection can never be taken for the answer to a new request.
   */
  #nextId = 1;

  constructor(options: LinkOptions) {
    this.#options = options;
    this.#timing = { ...TIMING, ...options.timing };
  }

  open(): void {
    void this.#run();
  }

  get status(): EngineStatus {
    return this.#status;
  }

  /** Told of every change from now on. */
  onStatus(listener: (status: EngineStatus) => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /**
   * Send a request and wait for its answer. One that was sent before the
   * connection went away is never sent again: the engine may have carried it
   * out, and creating something twice is worse than asking the user.
   */
  invoke(method: Method, params: object): Promise<Outcome> {
    const control = this.#control;
    if (control === undefined)
      return refused("not_connected", "Goober's engine is not connected");
    if (this.#waiting.size >= MAX_OPEN_REQUESTS || control.unsent >= MAX_UNSENT)
      return refused("too_many_requests", "too many requests are open");
    const id = this.#nextId++;
    let frame: Buffer;
    try {
      frame = encodeJson({ id, method, params });
    } catch (err) {
      if (!(err instanceof FrameError)) throw err;
      return refused("bad_request", "the request is too large");
    }
    return new Promise((settle) => {
      this.#waiting.set(id, { control, settle });
      control.send(frame);
    });
  }

  /** Deliver the event log to `outlet`, from after `sinceSeq`. */
  subscribe(sinceSeq: number, outlet: Outlet): void {
    const host = {
      connected: () => this.#address.promise,
      sleep: (milliseconds: number) => this.#sleep(milliseconds),
      backoff: (failures: number) => this.#pause(failures),
      patience: this.#timing.patience,
    };
    const follower = new Follower(host, sinceSeq, outlet, () =>
      this.#followers.delete(follower),
    );
    this.#followers.add(follower);
  }

  openTerminal(terminal: number, outlet: Outlet): void {
    this.#terminals.open(terminal, outlet);
  }

  /**
   * Let go of the engine, which keeps running. What was sent still reaches it,
   * and it finishes what it was asked for.
   */
  async close(): Promise<void> {
    if (this.#closing.signal.aborted) return;
    this.#closing.abort();
    this.#terminals.use(undefined);
    for (const follower of [...this.#followers]) follower.end();
    const control = this.#control;
    this.#control = undefined;
    if (control === undefined) return;
    this.#lose(control);
    await control.finish(GOODBYE);
  }

  async #run(): Promise<void> {
    let failures = 0;
    while (!this.#closing.signal.aborted) {
      const began = Date.now();
      const cause = await this.#connect();
      if (this.#closing.signal.aborted) return;
      if (cause === "lost" && Date.now() - began >= this.#timing.steady)
        failures = 0;
      let pause = this.#pause(failures++);
      if (cause === "no_engine") {
        // Not news during the first start of the day.
        if (this.#status.state !== "connecting") this.#fail(cause);
        const started = await this.#start();
        if (started === "started") {
          if (failures < 3) pause = 0;
        } else this.#fail(started === "failed" ? "start_failed" : cause);
      } else {
        this.#fail(cause);
        if (cause === "inside_terminal" || cause === "other_version")
          pause = this.#timing.longestPause;
      }
      await this.#sleep(pause);
    }
  }

  /** Connect, and stay until it is over. Says why it is. */
  async #connect(): Promise<Cause> {
    const { dataDir, log } = this.#options;
    const { patience } = this.#timing;
    let control: Connection | undefined;
    let stream: Connection | undefined;
    try {
      const found = await this.#greet();
      if (found === undefined) return "no_engine";
      control = found.control;
      stream = await Connection.open(found.address, "stream", patience);
      if (this.#closing.signal.aborted) return "lost";
      await this.#use(found.address, control, stream);
      return "lost";
    } catch (err) {
      if (!(err instanceof ConnectError)) {
        // The run directory is not what an engine leaves. Starting one puts it
        // right, or says what is wrong.
        log(`cannot use the run directory: ${(err as Error).message}`);
        return "no_engine";
      }
      log(`cannot connect: ${err.message}`);
      if (err.reason === "no_listener") return "no_engine";
      if (err.reason === "rejected")
        return err.code === "protocol_mismatch" ? "other_version" : "closed";
      const find = this.#options.diagnose ?? diagnose;
      return find(lockPath(dataDir));
    } finally {
      control?.destroy();
      stream?.destroy();
    }
  }

  /**
   * Read where the engine is and connect. A new engine can replace the token
   * between the two, and then the token has to be read again.
   */
  async #greet(): Promise<
    { address: Address; control: Connection } | undefined
  > {
    const { patience } = this.#timing;
    for (let attempt = 1; ; attempt++) {
      const address = await readRunDir(this.#options.dataDir);
      if (address === undefined) return undefined;
      try {
        const control = await Connection.open(address, "control", patience);
        return { address, control };
      } catch (err) {
        const stale =
          err instanceof ConnectError && err.code === "unauthorized";
        if (!stale || attempt === TOKEN_ATTEMPTS) throw err;
      }
    }
  }

  /** Serve the app over these two until either ends. */
  async #use(
    address: Address,
    control: Connection,
    stream: Connection,
  ): Promise<void> {
    const over = Promise.withResolvers<void>();
    control.listen({
      frame: ({ payload }) => this.#answer(payload),
      closed: over.resolve,
    });
    stream.listen({
      frame: (frame) => this.#terminals.output(frame),
      closed: over.resolve,
    });
    this.#terminals.use(stream);
    this.#control = control;
    this.#address.resolve(address);
    const { engine_version, capabilities } = control.welcome;
    this.#set({
      state: "connected",
      version: engine_version,
      services: capabilities,
    });
    this.#options.log(`connected to engine ${engine_version}`);
    await over.promise;

    this.#address = Promise.withResolvers();
    this.#control = undefined;
    this.#terminals.use(undefined);
    this.#lose(control);
    this.#fail("lost");
  }

  #answer(payload: Uint8Array): void {
    const message = decodeJson(payload) as Response;
    const waiting = this.#waiting.get(message.id);
    if (waiting === undefined) return;
    this.#waiting.delete(message.id);
    waiting.settle(
      "error" in message
        ? { error: message.error }
        : { result: message.result },
    );
  }

  /** Nobody is going to answer what was asked over this connection. */
  #lose(control: Connection): void {
    const message = "the connection to Goober's engine was lost";
    for (const [id, waiting] of this.#waiting) {
      if (waiting.control !== control) continue;
      this.#waiting.delete(id);
      waiting.settle({ error: appError("connection_lost", message) });
    }
  }

  async #start(): Promise<Started["outcome"]> {
    const started = await this.#options.startEngine();
    if (started.outcome === "failed")
      this.#options.log(`the engine did not start: ${started.complaint}`);
    return started.outcome;
  }

  #fail(cause: Cause): void {
    this.#set({ state: "reconnecting", cause });
  }

  #set(status: EngineStatus): void {
    if (this.#closing.signal.aborted) return;
    this.#status = status;
    for (const listener of this.#listeners) listener(status);
  }

  #pause(failures: number): number {
    const { firstPause, longestPause } = this.#timing;
    return Math.min(firstPause * 2 ** Math.min(failures, 16), longestPause);
  }

  #sleep(milliseconds: number): Promise<void> {
    const { signal } = this.#closing;
    return new Promise((resolve) => {
      if (signal.aborted) return resolve();
      const done = () => {
        clearTimeout(timer);
        signal.removeEventListener("abort", done);
        resolve();
      };
      const timer = setTimeout(done, milliseconds);
      signal.addEventListener("abort", done);
    });
  }
}

const refused = (code: AppErrorCode, message: string): Promise<Outcome> =>
  Promise.resolve({ error: appError(code, message) });
