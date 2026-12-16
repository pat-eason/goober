// An engine for tests that does what it is told: the real one cannot be made to
// answer late, hang up or speak another version. It keeps to docs/PROTOCOL.md
// otherwise, and leaves the same files in the run directory.

import { randomBytes } from "node:crypto";
import {
  type FileHandle,
  mkdir,
  mkdtemp,
  open,
  rm,
  writeFile,
} from "node:fs/promises";
import { createServer, type Server, type Socket } from "node:net";
import { join } from "node:path";
import {
  type Hello,
  PROTOCOL_VERSION,
  type Push,
  type Request,
} from "@goober/protocol";
import {
  decodeJson,
  encodeFrame,
  encodeJson,
  FrameDecoder,
} from "../frames.ts";

/** Short, because a socket path has to fit in 104 bytes. */
export const tempDir = (): Promise<string> => mkdtemp("/tmp/gb-app-");

export class Client {
  readonly socket: Socket;
  readonly hello: Hello;
  readonly requests: Request[] = [];
  /** Number of the view and bytes of every credit frame. */
  readonly credits: [number, number][] = [];

  constructor(socket: Socket, hello: Hello) {
    this.socket = socket;
    this.hello = hello;
  }

  answer(id: number, result: unknown): void {
    this.socket.write(encodeJson({ id, result }));
  }

  fail(id: number, code: string): void {
    this.socket.write(encodeJson({ id, error: { code, message: code } }));
  }

  /** False when the client is behind and the socket has to drain first. */
  push(message: Push): boolean {
    return this.socket.write(encodeJson(message));
  }

  /** Output for a view. Without any bytes it is the end of the view. */
  output(view: number, bytes: Uint8Array): boolean {
    const id = Buffer.alloc(4);
    id.writeUInt32BE(view);
    return this.socket.write(encodeFrame("output", Buffer.concat([id, bytes])));
  }
}

/** The answer to `terminal.attach`, for a snapshot of this many bytes. */
export const attached = (snapshot_bytes = 0) => ({
  cols: 80,
  rows: 24,
  snapshot_bytes,
});

export interface Behaviour {
  /** What happens to a connection that said hello. An error code refuses it. */
  greet?: (
    hello: Hello,
  ) => "welcome" | "hang_up" | { code: string } | undefined;
  /** Every request but `terminal.bind_stream`, which the stub answers. */
  request?: (client: Client, request: Request) => void;
  /** Answer `terminal.bind_stream` in another way. */
  bind?: (client: Client, id: number) => void;
  version?: { major: number; minor: number };
}

export class StubEngine {
  readonly clients: Client[] = [];
  readonly token = randomBytes(32).toString("hex");
  readonly #behaviour: Behaviour;
  readonly #dir: string;
  readonly #sockets = new Set<Socket>();
  /** Who asked for each binding that nobody has used. */
  readonly #bindings = new Map<string, Client>();
  #server: Server | undefined;
  #lock: FileHandle | undefined;

  static async start(
    dataDir: string,
    behaviour: Behaviour = {},
  ): Promise<StubEngine> {
    const engine = new StubEngine(dataDir, behaviour);
    await engine.#start();
    return engine;
  }

  private constructor(dataDir: string, behaviour: Behaviour) {
    this.#dir = join(dataDir, "run");
    this.#behaviour = behaviour;
  }

  /** The connections that are for control, or for output. */
  on(channel: "control" | "stream"): Client[] {
    return this.clients.filter(({ hello }) => hello.channel === channel);
  }

  /** The connections that asked for events. */
  followers(): Client[] {
    return this.clients.filter(({ requests }) =>
      requests.some(({ method }) => method === "events.subscribe"),
    );
  }

  async writeToken(token = this.token): Promise<void> {
    const path = join(this.#dir, "token");
    await rm(path, { force: true });
    await writeFile(path, token, { mode: 0o600 });
  }

  /** As if it was killed: connections end and nothing is cleaned up. */
  async stop(): Promise<void> {
    for (const socket of this.#sockets) socket.destroy();
    await new Promise((resolve) => this.#server?.close(resolve));
    await this.#lock?.close();
  }

  async #start(): Promise<void> {
    await mkdir(this.#dir, { recursive: true, mode: 0o700 });
    this.#lock = await open(join(this.#dir, "lock"), "a", 0o600);
    await this.writeToken();
    const path = join(this.#dir, "engine.sock");
    await rm(path, { force: true });
    const server = createServer((socket) => this.#serve(socket));
    this.#server = server;
    await new Promise<void>((resolve) => server.listen(path, resolve));
  }

  #serve(socket: Socket): void {
    this.#sockets.add(socket);
    socket.on("error", () => {});
    socket.on("close", () => this.#sockets.delete(socket));
    const frames = new FrameDecoder("control");
    const credits = new FrameDecoder("credit");
    let client: Client | undefined;
    socket.on("data", (chunk: Buffer) => {
      if (client?.hello.channel === "stream") {
        credits.feed(chunk);
        for (let next = credits.next(); next; next = credits.next()) {
          const view = new DataView(next.payload.buffer);
          client.credits.push([view.getUint32(0), view.getUint32(4)]);
        }
        return;
      }
      frames.feed(chunk);
      for (let next = frames.next(); next; next = frames.next()) {
        const message = decodeJson(next.payload);
        if (client === undefined) {
          client = this.#greet(socket, message as Hello);
          if (client === undefined) return;
        } else this.#request(client, message as Request);
      }
    });
  }

  #request(client: Client, request: Request): void {
    if (request.method !== "terminal.bind_stream") {
      client.requests.push(request);
      this.#behaviour.request?.(client, request);
    } else if (this.#behaviour.bind) {
      this.#behaviour.bind(client, request.id);
    } else {
      const binding = randomBytes(32).toString("hex");
      this.#bindings.set(binding, client);
      client.answer(request.id, { binding, expires_in_ms: 30_000 });
    }
  }

  #greet(socket: Socket, hello: Hello): Client | undefined {
    const { greet, version = PROTOCOL_VERSION } = this.#behaviour;
    const owner = this.#bindings.get(hello.binding ?? "");
    const reply = greet?.(hello) ?? this.#judge(hello, owner);
    if (reply === "hang_up") {
      socket.destroy();
      return undefined;
    }
    if (reply !== "welcome") {
      socket.end(encodeJson({ error: { ...reply, message: "refused" } }));
      return undefined;
    }
    const welcome = {
      protocol: version,
      engine_version: "stub",
      capabilities: ["engine"],
      scopes: ["all"],
    };
    const client = new Client(socket, hello);
    this.clients.push(client);
    // The stream connection goes with the control connection it belongs to.
    owner?.socket.once("close", () => socket.destroy());
    socket.write(encodeJson({ welcome }));
    return client;
  }

  #judge(hello: Hello, owner: Client | undefined) {
    if (hello.token !== this.token) return { code: "unauthorized" };
    if (hello.channel === "control") return "welcome" as const;
    // Good for one attempt.
    this.#bindings.delete(hello.binding ?? "");
    return owner === undefined || owner.socket.destroyed
      ? { code: "stream_not_bound" }
      : ("welcome" as const);
  }
}

export const event = (seq: number, data = {}): Push => ({
  push: "event",
  seq,
  ts: 0,
  actor: "user",
  kind: "session.created",
  entity_type: "session",
  entity_id: `s${seq}`,
  data,
});
