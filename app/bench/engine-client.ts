// Client for the stream server of `engine-bench serve`. The frames are
// described in bench/README.md. Used by the main process and by the runner.

import { createConnection, type Socket } from "node:net";
import type { Attached } from "./shared.ts";

const CONTROL = 0x01;
const OUTPUT = 0x02;
const CREDIT = 0x03;
const HEADER = 5;
const TERMINAL_ID = 4;
const MAX_CONTROL = 4 * 1024 * 1024;
const MAX_OUTPUT = 256 * 1024 + TERMINAL_ID;

export interface View {
  attached(info: Attached): void;
  /** May be part of a frame. The bytes are only valid during the call. */
  output(bytes: Uint8Array): void;
  ended(): void;
}

interface Waiting {
  resolve(result: unknown): void;
  reject(reason: Error): void;
  view: View | undefined;
}

/**
 * Splits the byte stream into frames. Output is passed on in the pieces it
 * arrives in, so a large frame is neither held back nor copied here.
 */
export class FrameReader {
  #head = Buffer.alloc(0);
  #kind = 0;
  #left = 0;
  #terminal = -1;
  #control: Uint8Array[] = [];
  readonly #onControl: (json: string) => void;
  readonly #onOutput: (terminal: number, bytes: Uint8Array) => void;

  constructor(
    onControl: (json: string) => void,
    onOutput: (terminal: number, bytes: Uint8Array) => void,
  ) {
    this.#onControl = onControl;
    this.#onOutput = onOutput;
  }

  push(chunk: Uint8Array): void {
    let at = 0;
    while (at < chunk.length) {
      if (this.#left === 0) {
        at = this.#readHead(chunk, at);
        continue;
      }
      const part = chunk.subarray(at, at + this.#left);
      at += part.length;
      this.#left -= part.length;
      if (this.#kind === OUTPUT) {
        this.#onOutput(this.#terminal, part);
      } else {
        this.#control.push(Uint8Array.from(part));
        if (this.#left === 0) {
          const json = Buffer.concat(this.#control).toString("utf8");
          this.#control = [];
          this.#onControl(json);
        }
      }
    }
  }

  #readHead(chunk: Uint8Array, start: number): number {
    const kind = this.#head.length > 4 ? this.#head[4] : undefined;
    const want = kind === OUTPUT ? HEADER + TERMINAL_ID : HEADER;
    const part = chunk.subarray(start, start + want - this.#head.length);
    this.#head = Buffer.concat([this.#head, part]);
    if (this.#head.length < want) return start + part.length;

    const length = this.#head.readUInt32BE(0);
    this.#kind = this.#head[4] as number;
    if (this.#kind === OUTPUT) {
      if (length < TERMINAL_ID || length > MAX_OUTPUT)
        throw new Error("bad output frame");
      if (this.#head.length === HEADER) return start + part.length;
      this.#terminal = this.#head.readUInt32BE(HEADER);
      this.#left = length - TERMINAL_ID;
    } else if (this.#kind === CONTROL && length > 0 && length <= MAX_CONTROL) {
      this.#left = length;
    } else {
      throw new Error("bad frame");
    }
    this.#head = Buffer.alloc(0);
    return start + part.length;
  }
}

export class EngineClient {
  readonly #socket: Socket;
  readonly #waiting = new Map<number, Waiting>();
  readonly #views = new Map<number, View>();
  #nextId = 1;
  #closed: Error | undefined;

  static connect(
    path: string,
    onLost: (err: Error) => void = () => {},
  ): Promise<EngineClient> {
    return new Promise((resolve, reject) => {
      const socket = createConnection(path);
      socket.once("error", reject);
      socket.once("connect", () => {
        socket.off("error", reject);
        resolve(new EngineClient(socket, onLost));
      });
    });
  }

  private constructor(socket: Socket, onLost: (err: Error) => void) {
    this.#socket = socket;
    const reader = new FrameReader(
      (json) => this.#control(JSON.parse(json)),
      (terminal, bytes) => this.#views.get(terminal)?.output(bytes),
    );
    const lost = (err: Error) => {
      if (this.#closed) return;
      this.#closed = err;
      for (const waiting of this.#waiting.values()) waiting.reject(err);
      this.#waiting.clear();
      onLost(err);
    };
    socket.on("data", (chunk) => {
      try {
        reader.push(chunk as Buffer);
      } catch (err) {
        socket.destroy(err as Error);
      }
    });
    socket.on("error", lost);
    socket.on("close", () => lost(new Error("the engine closed the socket")));
  }

  request<T = unknown>(
    method: string,
    params: Record<string, unknown> = {},
    view?: View,
  ): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      if (this.#closed) return reject(this.#closed);
      const id = this.#nextId++;
      this.#waiting.set(id, {
        resolve: resolve as (result: unknown) => void,
        reject,
        view,
      });
      const body = Buffer.from(JSON.stringify({ id, method, params }));
      this.#send(CONTROL, body);
    });
  }

  /**
   * Show a terminal in `view`. The view is registered while the response is
   * being read, because the snapshot can be in the same chunk.
   */
  attach(terminal: number, view: View): Promise<unknown> {
    return this.request("attach", { terminal }, view);
  }

  credit(terminal: number, bytes: number): void {
    const body = Buffer.alloc(8);
    body.writeUInt32BE(terminal, 0);
    body.writeUInt32BE(bytes, 4);
    this.#send(CREDIT, body);
  }

  close(): void {
    this.#closed ??= new Error("closed");
    this.#socket.destroy();
  }

  #send(kind: number, body: Buffer): void {
    const head = Buffer.alloc(HEADER);
    head.writeUInt32BE(body.length, 0);
    head[4] = kind;
    this.#socket.write(Buffer.concat([head, body]));
  }

  #control(message: {
    id?: number;
    result?: unknown;
    error?: string;
    event?: string;
    terminal?: number;
  }): void {
    if (message.event === "ended") {
      this.#views.get(message.terminal as number)?.ended();
      return;
    }
    const waiting = this.#waiting.get(message.id as number);
    if (!waiting) return;
    this.#waiting.delete(message.id as number);
    if (message.error !== undefined) {
      waiting.reject(new Error(message.error));
      return;
    }
    if (waiting.view) {
      const info = message.result as Attached & { terminal: number };
      this.#views.set(info.terminal, waiting.view);
      waiting.view.attached(info);
    }
    waiting.resolve(message.result);
  }
}
