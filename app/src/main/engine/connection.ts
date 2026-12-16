// One connection to the engine, from the handshake to the end.

import { createConnection, type Socket } from "node:net";
import {
  type Hello,
  PROTOCOL_VERSION,
  type Reply,
  type Welcome,
} from "@goober/protocol";
import {
  decodeJson,
  encodeJson,
  type Frame,
  FrameDecoder,
  FrameError,
} from "./frames.ts";

/**
 * Why there is no connection.
 *
 * - `no_listener`: there is no socket, or nobody behind it.
 * - `silent`: it was closed, or nothing came, before any answer.
 * - `rejected`: the engine answered with an error, which is in `code`.
 */
export class ConnectError extends Error {
  readonly reason: "no_listener" | "silent" | "rejected";
  readonly code: string | undefined;

  constructor(reason: ConnectError["reason"], code?: string) {
    super(code ?? reason);
    this.reason = reason;
    this.code = code;
  }
}

export interface Address {
  socket: string;
  token: string;
}

/**
 * A stream connection belongs to the control connection that `binding` was
 * asked for on, and gets the output of that one's views and of no other.
 */
export type Purpose =
  { channel: "control" } | { channel: "stream"; binding: string };

export interface Listener {
  frame(frame: Frame): void;
  /** Once, whoever closed it. No frame follows. */
  closed(): void;
}

export class Connection {
  readonly #socket: Socket;
  readonly #decoder: FrameDecoder;
  #welcome: Welcome | undefined;
  #listener: Listener | undefined;
  #paused = true;
  #draining = false;
  #closed = false;

  /**
   * Connect and shake hands. Rejects with a [`ConnectError`]. No frame is lost
   * between this and [`listen`], however soon the engine sends one.
   */
  static open(
    address: Address,
    purpose: Purpose,
    patience: number,
  ): Promise<Connection> {
    return new Promise((resolve, reject) => {
      const socket = createConnection(address.socket);
      const decoder = new FrameDecoder(
        purpose.channel === "control" ? "control" : "output",
      );
      const connection = new Connection(socket, decoder);
      // The handshake is JSON on either channel.
      const greeting = new FrameDecoder("control");
      const timer = setTimeout(() => fail("silent"), patience);
      const fail = (reason: ConnectError["reason"], code?: string) => {
        clearTimeout(timer);
        socket.destroy();
        // Does nothing after it has resolved.
        reject(new ConnectError(reason, code));
      };
      let connected = false;
      socket.on("error", (err: NodeJS.ErrnoException) => {
        const nobody = err.code === "ENOENT" || err.code === "ECONNREFUSED";
        fail(!connected && nobody ? "no_listener" : "silent");
      });
      socket.on("close", () => {
        fail("silent");
        connection.#end();
      });
      socket.once("connect", () => {
        connected = true;
        const hello: Hello = {
          protocol: PROTOCOL_VERSION,
          client_kind: "app",
          ...purpose,
          token: address.token,
        };
        socket.write(encodeJson(hello));
      });
      const greet = (chunk: Buffer) => {
        try {
          greeting.feed(chunk);
          const frame = greeting.next();
          if (frame === undefined) return;
          const reply = decodeJson(frame.payload) as Reply;
          if ("error" in reply) {
            fail("rejected", reply.error.code);
            return;
          }
          checkVersion(reply.welcome);
          connection.#welcome = reply.welcome;
          socket.off("data", greet);
          socket.pause();
          decoder.feed(greeting.rest());
          socket.on("data", (more) => connection.#receive(more as Buffer));
          socket.pause();
          clearTimeout(timer);
          resolve(connection);
        } catch (err) {
          if (err instanceof ConnectError) fail(err.reason, err.code);
          else fail("silent");
        }
      };
      socket.on("data", greet);
    });
  }

  private constructor(socket: Socket, decoder: FrameDecoder) {
    this.#socket = socket;
    this.#decoder = decoder;
  }

  get welcome(): Welcome {
    return this.#welcome as Welcome;
  }

  get closed(): boolean {
    return this.#closed;
  }

  /** Bytes that were sent and that the engine has not taken yet. */
  get unsent(): number {
    return this.#socket.writableLength;
  }

  listen(listener: Listener): void {
    this.#listener = listener;
    if (this.#closed) listener.closed();
    else this.resume();
  }

  send(frame: Buffer): void {
    if (!this.#closed) this.#socket.write(frame);
  }

  /**
   * Take nothing more, from the next frame on. What the engine sends then fills
   * the socket, and after that it has to wait or drop this client.
   */
  pause(): void {
    this.#paused = true;
    this.#socket.pause();
  }

  resume(): void {
    this.#paused = false;
    this.#drain();
  }

  /** Close it now. What was sent and not taken yet may be lost. */
  destroy(): void {
    this.#socket.destroy();
  }

  /** Close it once everything sent has been handed over, or after `patience`. */
  finish(patience: number): Promise<void> {
    return new Promise((resolve) => {
      if (this.#closed) return resolve();
      const timer = setTimeout(() => this.#socket.destroy(), patience);
      this.#socket.once("close", () => {
        clearTimeout(timer);
        resolve();
      });
      this.#socket.end(() => this.#socket.destroy());
    });
  }

  #receive(chunk: Buffer): void {
    this.#decoder.feed(chunk);
    this.#drain();
  }

  #drain(): void {
    // A listener may resume while it is being told of a frame.
    if (this.#draining) return;
    this.#draining = true;
    try {
      while (!this.#paused && !this.#socket.destroyed) {
        const frame = this.#decoder.next();
        if (frame === undefined) {
          this.#socket.resume();
          break;
        }
        this.#listener?.frame(frame);
      }
    } catch (err) {
      if (!(err instanceof FrameError)) throw err;
      this.#socket.destroy();
    } finally {
      this.#draining = false;
    }
  }

  #end(): void {
    this.#closed = true;
    this.#listener?.closed();
  }
}

/** The engine checks this too. An engine that forgot to is no better. */
function checkVersion({ protocol }: Welcome): void {
  const { major, minor } = PROTOCOL_VERSION;
  if (protocol.major !== major || protocol.minor !== minor)
    throw new ConnectError("rejected", "protocol_mismatch");
}
