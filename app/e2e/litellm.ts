// A stand-in for a LiteLLM proxy on this machine. It counts what reaches it.

import { once } from "node:events";
import { createServer, type IncomingHttpHeaders, type Server } from "node:http";
import type { AddressInfo } from "node:net";

export interface Asked {
  path: string;
  /** Without "Bearer ". Undefined when none was sent. */
  key: string | undefined;
  body: { model?: string; messages?: { role: string; content: string }[] };
}

const keyIn = ({ authorization }: IncomingHttpHeaders) =>
  authorization?.replace(/^Bearer /, "");

export class StubProxy {
  readonly asked: Asked[] = [];
  /** How often it was asked what is behind the names. It says that it may not tell. */
  askedAbout = 0;
  connections = 0;
  /** What `GET /v1/models` says. */
  models: string[] = ["coder-large", "writer-small", "team-finetune-v2"];
  /** The only key that it takes. Undefined takes any, and none. */
  key: string | undefined;
  /** What the next replies say, in order. */
  readonly says: string[] = [];
  readonly #server: Server;

  constructor() {
    this.#server = createServer(async (request, response) => {
      let text = "";
      for await (const piece of request) text += piece;
      const path = request.url ?? "";
      if (path === "/v1/model/info") {
        this.askedAbout += 1;
        response.writeHead(403).end();
        return;
      }
      const key = keyIn(request.headers);
      this.asked.push({ path, key, body: text ? JSON.parse(text) : {} });
      const json = (status: number, body: object) =>
        response
          .writeHead(status, { "content-type": "application/json" })
          .end(JSON.stringify(body));
      if (this.key !== undefined && key !== this.key)
        return json(401, {
          error: { type: "token_not_found_in_db", message: "no", code: "401" },
        });
      if (path === "/v1/models")
        return json(200, {
          object: "list",
          data: this.models.map((id) => ({ id, object: "model" })),
        });
      const events = [
        { choices: [{ delta: { content: this.says.shift() ?? "Hello." } }] },
        { choices: [{ delta: {}, finish_reason: "stop" }] },
        { choices: [], usage: { prompt_tokens: 100, completion_tokens: 10 } },
      ];
      response.writeHead(200, { "content-type": "text/event-stream" });
      for (const event of events)
        response.write(`data: ${JSON.stringify(event)}\n\n`);
      response.end("data: [DONE]\n\n");
    });
    this.#server.on("connection", () => {
      this.connections += 1;
    });
  }

  static async start(): Promise<StubProxy> {
    const proxy = new StubProxy();
    proxy.#server.listen(0, "127.0.0.1");
    await once(proxy.#server, "listening");
    return proxy;
  }

  /** `localhost:4000`, with a port of its own. */
  get short(): string {
    return `localhost:${(this.#server.address() as AddressInfo).port}`;
  }

  get address(): string {
    return `http://${this.short}`;
  }

  stop(): void {
    this.#server.close();
    this.#server.closeAllConnections();
  }
}
