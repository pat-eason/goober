// The app's link to the engine: finds it, starts it if there is none, and keeps
// connecting for as long as the app runs.

import type {
  Method,
  Outcome,
  Response,
  StreamBinding,
} from "@goober/protocol";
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
import { endView, Views } from "./views.ts";

/** Requests that may wait for an answer. The engine runs 64 at once. */
export const MAX_OPEN_REQUESTS = 256;

/** Bytes of requests that may wait for the engine to take them. */
const MAX_UNSENT = 16 * 1024 * 1024;

/** How often a token is read again before it counts as refused. */
const TOKEN_ATTEMPTS = 3;

/** How often a binding for the stream connection is asked for at once. */
const BINDING_ATTEMPTS = 3;

const LOST = "connection_lost" satisfies AppErrorCode;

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
  /** Ends every pause and every wait for a connection. */
  readonly #closing = new AbortController();
  #status: EngineStatus = { state: "connecting" };
  #control: Connection | undefined;
  #views: Views | undefined;
  #address = Promise.withResolvers<Address>();
  /**
   * Counts on across connections. So an answer that belongs to an old
   * connection can never be taken for the answer to a new request.
   */
  #nextId = 1;
  /** The same for views of terminals. The engine only wants them to grow. */
  #nextView = 1;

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
    return this.#ask(control, method, params);
  }

  /** Send a request over `control`, whether or not the app may use it yet. */
  #ask(control: Connection, method: Method, params: object): Promise<Outcome> {
    if (control.closed) return refused(LOST, "the connection has ended");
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

  /**
   * The same as `invoke`, for something that the engine tells only to the
   * connection that asked. It is told to `outlet`, after `subscribe`.
   */
  invokeOver(
    outlet: Outlet | undefined,
    method: Method,
    params: object,
  ): Promise<Outcome> {
    for (const follower of this.#followers)
      if (outlet !== undefined && follower.isFor(outlet))
        return follower.ask(method, params);
    return refused("not_connected", "this page does not follow the events");
  }

  /** Show a terminal on `outlet`, with `credit` bytes to begin with. */
  openTerminal(terminal: string, credit: number, outlet: Outlet): void {
    if (this.#views === undefined) endView(outlet, { ended: "lost" });
    else void this.#views.open(terminal, credit, outlet);
  }

  /**
   * Let go of the engine, which keeps running. What was sent still reaches it,
   * and it finishes what it was asked for.
   */
  async close(): Promise<void> {
    if (this.#closing.signal.aborted) return;
    this.#closing.abort();
    this.#views?.end();
    this.#views = undefined;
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
    const open: Connection[] = [];
    try {
      const found = await this.#greet();
      if (found === undefined) return "no_engine";
      const { address, control } = found;
      open.push(control);
      const over = Promise.withResolvers<void>();
      let views: Views | undefined;
      // It is needed before there is a stream connection, to ask for the right
      // to have one.
      control.listen({
        frame: ({ payload }) => this.#answer(payload),
        closed: () => {
          // First, so that a view is told that the connection was lost and not
          // that its request was.
          views?.end();
          this.#lose(control);
          over.resolve();
        },
      });
      const stream = await this.#openStream(address, control);
      open.push(stream);
      if (this.#closing.signal.aborted) return "lost";
      const serving = new Views({
        stream,
        ask: (method, params) => this.#ask(control, method, params),
        nextNumber: () => this.#nextView++,
      });
      views = serving;
      // One without the other is of no use, so when either ends both are made
      // again.
      stream.listen({
        frame: (frame) => serving.output(frame),
        closed: () => {
          serving.end();
          over.resolve();
        },
      });
      await this.#serve(address, control, serving, over.promise);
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
      for (const connection of open) connection.destroy();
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
        const purpose = { channel: "control" } as const;
        const control = await Connection.open(address, purpose, patience);
        return { address, control };
      } catch (err) {
        const stale =
          err instanceof ConnectError && err.code === "unauthorized";
        if (!stale || attempt === TOKEN_ATTEMPTS) throw err;
      }
    }
  }

  /**
   * Open the stream connection that belongs to `control`. A binding is good for
   * one attempt and for a short time. When the engine does not take one, that
   * says nothing about the engine, so ask for another.
   */
  async #openStream(
    address: Address,
    control: Connection,
  ): Promise<Connection> {
    const { patience } = this.#timing;
    for (let attempt = 1; ; attempt++) {
      // As long as for a handshake, which this is a part of.
      const timer = setTimeout(() => control.destroy(), patience);
      const bound = await this.#ask(control, "terminal.bind_stream", {});
      clearTimeout(timer);
      if ("error" in bound) {
        const { code } = bound.error;
        // Without control there is nobody to say why it ended.
        if (code === LOST) throw new ConnectError("silent");
        throw new ConnectError("rejected", code);
      }
      const { binding } = bound.result as StreamBinding;
      const purpose = { channel: "stream", binding } as const;
      try {
        return await Connection.open(address, purpose, patience);
      } catch (err) {
        const unbound =
          err instanceof ConnectError && err.code === "stream_not_bound";
        if (!unbound || attempt === BINDING_ATTEMPTS) throw err;
      }
    }
  }

  /** Serve the app until `over`. */
  async #serve(
    address: Address,
    control: Connection,
    views: Views,
    over: Promise<void>,
  ): Promise<void> {
    this.#views = views;
    this.#control = control;
    this.#address.resolve(address);
    const { engine_version, capabilities } = control.welcome;
    this.#set({
      state: "connected",
      version: engine_version,
      services: capabilities,
    });
    this.#options.log(`connected to engine ${engine_version}`);
    await over;

    this.#address = Promise.withResolvers();
    this.#control = undefined;
    this.#views = undefined;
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
      waiting.settle({ error: appError(LOST, message) });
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
