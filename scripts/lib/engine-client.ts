// A small client for the engine's control connection, for scripts and for
// end-to-end tests that script the providers of an engine built with
// `test-providers`. docs/PROTOCOL.md describes what goes over the socket. The
// app has a client of its own.

import { readFileSync } from "node:fs";
import { createConnection, type Socket } from "node:net";
import { join } from "node:path";
import {
  FRAME_HEADER_LENGTH,
  FRAME_TYPE,
  PROTOCOL_VERSION,
} from "../../packages/protocol/src/generated/constants.ts";

type Json = Record<string, unknown>;

/** What the engine sends without being asked. */
export type Pushed = Json & { push: string; kind?: string };

export class EngineClient {
  readonly #socket: Socket;
  #received = Buffer.alloc(0);
  #messages: Json[] = [];
  #pushed: Pushed[] = [];
  #wake: (() => void) | undefined;
  #closed = false;
  #lastId = 0;

  private constructor(socket: Socket) {
    this.#socket = socket;
    socket.on("data", (chunk) => this.#take(chunk));
    const end = () => {
      this.#closed = true;
      this.#wake?.();
    };
    socket.on("close", end);
    socket.on("error", end);
  }

  /** Connects to the engine of a data directory, which has to be running. */
  static async connect(dataDir: string): Promise<EngineClient> {
    const run = join(dataDir, "run");
    const token = readFileSync(join(run, "token"), "utf8").trim();
    const client = new EngineClient(createConnection(join(run, "engine.sock")));
    client.#send({
      protocol: PROTOCOL_VERSION,
      client_kind: "app",
      channel: "control",
      token,
    });
    const reply = await client.#next((message) =>
      "welcome" in message || "error" in message ? message : undefined,
    );
    if (!("welcome" in reply))
      throw new Error(`refused: ${JSON.stringify(reply)}`);
    return client;
  }

  /** The result of a request. Throws with the code of an error. */
  async call(method: string, params: Json = {}): Promise<Json> {
    this.#lastId += 1;
    const id = this.#lastId;
    this.#send({ id, method, params });
    const answer = await this.#next((message) =>
      message.id === id ? message : undefined,
    );
    if (answer.error)
      throw new Error(`${method}: ${JSON.stringify(answer.error)}`);
    return answer.result as Json;
  }

  /** The next event or live message of this kind. Earlier ones are dropped. */
  async until(kind: string): Promise<Pushed> {
    for (;;) {
      const pushed = this.#pushed.shift();
      if (pushed?.kind === kind) return pushed;
      if (!pushed) await this.#more();
    }
  }

  close(): void {
    this.#socket.destroy();
  }

  #send(message: Json): void {
    const payload = Buffer.from(JSON.stringify(message));
    const head = Buffer.alloc(FRAME_HEADER_LENGTH);
    head.writeUInt32BE(payload.length, 0);
    head.writeUInt8(FRAME_TYPE.control, 4);
    this.#socket.write(Buffer.concat([head, payload]));
  }

  #take(chunk: Buffer): void {
    this.#received = Buffer.concat([this.#received, chunk]);
    while (this.#received.length >= FRAME_HEADER_LENGTH) {
      const end = FRAME_HEADER_LENGTH + this.#received.readUInt32BE(0);
      if (this.#received.length < end) break;
      const payload = this.#received.subarray(FRAME_HEADER_LENGTH, end);
      const message = JSON.parse(payload.toString("utf8")) as Json;
      if ("push" in message) this.#pushed.push(message as Pushed);
      else this.#messages.push(message);
      this.#received = this.#received.subarray(end);
    }
    this.#wake?.();
  }

  async #next(pick: (message: Json) => Json | undefined): Promise<Json> {
    for (;;) {
      for (const [index, message] of this.#messages.entries()) {
        if (!pick(message)) continue;
        this.#messages.splice(index, 1);
        return message;
      }
      await this.#more();
    }
  }

  #more(): Promise<void> {
    if (this.#closed) throw new Error("the engine closed the connection");
    return new Promise((resolve) => {
      this.#wake = resolve;
    });
  }
}
