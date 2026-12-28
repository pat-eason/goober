// A stand-in for OpenAI on this Mac, for agents on a ChatGPT plan: the server for
// the sign-in and the one that answers, both on one port. It counts what reaches it.
// What it says is written by hand from the names in OpenAI's pages. The engine is
// told to go there, so nothing in such a test reaches OpenAI.

import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { once } from "node:events";
import {
  createServer,
  type IncomingMessage,
  type Server,
  type ServerResponse,
} from "node:http";
import type { AddressInfo } from "node:net";
import { CHANNEL } from "../src/preload/api.ts";
import type { Asks } from "./claude-tool.ts";
import { expect } from "./goober.ts";
import type { Workspace } from "./workspace.ts";

/** Where the engine finds the stand-in for the sign-in. */
const SIGN_IN = "/goober-chatgpt-auth-stub";

/** How a reply goes on after its text. */
type End = "completed" | "failed" | "incomplete" | "open";
export type Reply =
  | { text?: string; end?: End }
  /** It asks Goober for these, and says nothing yet. */
  | { asks: readonly Asks[] }
  /** What it is turned away with. */
  | { status: number; code: string };

interface Grant {
  client: string;
  nonce: string;
  challenge: string;
  scope: string;
}

const base64 = (value: object) =>
  Buffer.from(JSON.stringify(value)).toString("base64url");

const json = (response: ServerResponse, status: number, body: object) =>
  response
    .writeHead(status, { "content-type": "application/json" })
    .end(JSON.stringify(body));

const refuse = (response: ServerResponse, status: number, code: string) =>
  json(response, status, { error: { code, message: "A canary of OpenAI's." } });

export class OpenAi {
  /** By their ids and names, in this order. */
  models: [id: string, name: string][] = [
    ["gpt-sol", "Sol"],
    ["gpt-luna", "Luna"],
  ];
  /** What whoever asks for the models gets instead. */
  noModels: { status: number; code: string } | "gone" | undefined;
  /** What the next requests for a reply get, in order. Then it is "Hello.". */
  readonly replies: Reply[] = [];
  /** How often it was asked for its models. */
  lists = 0;
  /** What was asked for a reply. */
  readonly asked: { model: string; input: unknown; tools: string[] }[] = [];
  /** How often the server for the sign-in was asked. */
  signIns = 0;

  readonly #server: Server;
  readonly #keys = generateKeyPairSync("rsa", { modulusLength: 2_048 });
  readonly #grants = new Map<string, Grant>();
  #held: Promise<void> | undefined;
  #letGo: () => void = () => {};
  #number = 0;

  private constructor() {
    this.#server = createServer((request, response) => {
      void this.#answer(request, response);
    });
  }

  static async start(): Promise<OpenAi> {
    const it = new OpenAi();
    it.#server.listen(0, "127.0.0.1");
    await once(it.#server, "listening");
    return it;
  }

  stop(): void {
    this.#letGo();
    this.#server.close();
    this.#server.closeAllConnections();
  }

  get #origin(): string {
    return `http://127.0.0.1:${(this.#server.address() as AddressInfo).port}`;
  }

  /** The list stays away until it is let go. Resolves with what does that. */
  holdModels(): () => void {
    const { promise, resolve } = Promise.withResolvers<void>();
    this.#held = promise;
    this.#letGo = () => {
      this.#held = undefined;
      resolve();
    };
    return this.#letGo;
  }

  /** From now on this engine takes it for OpenAI. */
  async standsIn(ws: Workspace): Promise<void> {
    const { port } = this.#server.address() as AddressInfo;
    // Longer than any test takes, however slow the machine is.
    const long = { patience_ms: 3_600_000, wait_ms: 3_600_000 };
    await ws.scripted(async (engine) => {
      await engine.call("fake_chatgpt.stub", { port, ...long });
      await engine.call("fake.chatgpt", { port });
    });
  }

  /** The user has signed in, and has chosen limits for plans. */
  async signIn(ws: Workspace, limits = true): Promise<void> {
    await ws.scripted(async (engine) => {
      const { ticket } = await engine.call("chatgpt.sign_in_notice");
      const { address } = await engine.call("chatgpt.sign_in_start", {
        ticket,
      });
      await this.#sayYes(`${address}`);
    });
    if (limits)
      await ws.call("limits.set_plan", {
        burst_ask: { requests: 20 },
        daily_stop: { requests: 300 },
      });
    await this.#signedIn(ws);
  }

  /**
   * The browser never opens: the click in the app comes here. Resolves with what
   * plays the user there, who says yes.
   */
  async insteadOfBrowser(ws: Workspace): Promise<() => Promise<void>> {
    await ws.goober.app.evaluate(({ ipcMain }, channel) => {
      ipcMain.removeHandler(channel);
      // The page hears that it waits once the engine does, and not before.
      ipcMain.handle(channel, async (_, ticket: string) => {
        await new Promise<void>((begun) =>
          Object.assign(globalThis, { ticket, begun }),
        );
        return { state: "waiting" };
      });
    }, CHANNEL.chatgptSignIn);
    return async () => {
      const given = () =>
        ws.goober.app.evaluate(
          () => (globalThis as unknown as { ticket?: string }).ticket ?? "",
        );
      await expect.poll(given).not.toBe("");
      const ticket = await given();
      await ws.scripted(async (engine) => {
        const { address } = await engine.call("chatgpt.sign_in_start", {
          ticket,
        });
        await ws.goober.app.evaluate(() =>
          (globalThis as unknown as { begun(): void }).begun(),
        );
        await this.#sayYes(`${address}`);
      });
      await this.#signedIn(ws);
    };
  }

  async #signedIn(ws: Workspace): Promise<void> {
    await expect
      .poll(async () => (await ws.call("chatgpt.sign_in_state", {})).phase)
      .toBe("signed_in");
  }

  /** What the browser does once the user has said yes on OpenAI's page. */
  async #sayYes(address: string): Promise<void> {
    if (!address.startsWith(`${this.#origin}${SIGN_IN}/authorize?`))
      throw new Error("that sign-in would go to OpenAI");
    const query = new URL(address).searchParams;
    const of = (name: string) => query.get(name) ?? "";
    this.#number += 1;
    const code = `code-${this.#number}`;
    // A first sign-in brings the id of the client that OpenAI made for it.
    const isNew = of("client_id") === "dynamic_agent_client";
    const client = isNew ? "oaiapp_stand_in" : of("client_id");
    this.#grants.set(code, {
      client,
      nonce: of("nonce"),
      challenge: of("code_challenge"),
      scope: of("scope"),
    });
    const back = new URL(of("redirect_uri"));
    if (back.hostname !== "127.0.0.1") throw new Error("not this Mac");
    back.search = `${new URLSearchParams({
      code,
      state: of("state"),
      scope: of("scope"),
      ...(isNew && { client_id: client }),
    })}`;
    await (await fetch(back)).text();
  }

  async #answer(
    request: IncomingMessage,
    response: ServerResponse,
  ): Promise<void> {
    let text = "";
    for await (const piece of request) text += piece;
    const path = request.url ?? "";
    if (path.startsWith(`${SIGN_IN}/`)) {
      this.signIns += 1;
      return this.#answerSignIn(path.slice(SIGN_IN.length), text, response);
    }
    if (path === "/v1/models") return this.#answerModels(response);
    if (path !== "/v1/responses") return void response.writeHead(404).end();
    const { model, input, tools } = JSON.parse(text);
    // All of Goober's are in one namespace.
    const names = (tools?.[0]?.tools ?? []).map(
      ({ name }: { name: string }) => name,
    );
    this.asked.push({ model, input, tools: names });
    this.#reply(this.replies.shift() ?? { text: "Hello." }, response);
  }

  #answerSignIn(path: string, text: string, response: ServerResponse): void {
    if (path === "/keys") {
      const key = this.#keys.publicKey.export({ format: "jwk" });
      const more = { use: "sig", alg: "RS256", kid: "one" };
      return void json(response, 200, { keys: [{ ...key, ...more }] });
    }
    if (path === "/revoke") return void response.writeHead(200).end();
    const form = new URLSearchParams(text);
    const grant = this.#grants.get(form.get("code") ?? "");
    const verifier = form.get("code_verifier") ?? "";
    const fits = createHash("sha256").update(verifier).digest("base64url");
    if (path !== "/token" || grant?.challenge !== fits)
      return void json(response, 400, { error: "invalid_grant" });
    this.#grants.delete(form.get("code") ?? "");
    const now = Math.floor(Date.now() / 1_000);
    const claims = {
      iss: `${this.#origin}${SIGN_IN}`,
      aud: grant.client,
      sub: "user-stand-in",
      nonce: grant.nonce,
      iat: now,
      exp: now + 3_600,
      name: "Sam Rivera",
    };
    const head = { alg: "RS256", typ: "JWT", kid: "one" };
    const signed = `${base64(head)}.${base64(claims)}`;
    const by = sign("sha256", Buffer.from(signed), this.#keys.privateKey);
    json(response, 200, {
      access_token: `access-${this.#number}`,
      refresh_token: `refresh-${this.#number}`,
      id_token: `${signed}.${by.toString("base64url")}`,
      token_type: "Bearer",
      expires_in: 3_600,
      scope: grant.scope,
    });
  }

  async #answerModels(response: ServerResponse): Promise<void> {
    this.lists += 1;
    await this.#held;
    const { noModels } = this;
    if (noModels === "gone") return void response.destroy();
    if (noModels) return void refuse(response, noModels.status, noModels.code);
    json(response, 200, {
      models: this.models.map(([slug, display_name]) => ({
        slug,
        display_name,
        visibility: "list",
      })),
    });
  }

  #reply(reply: Reply, response: ServerResponse): void {
    if ("status" in reply)
      return void refuse(response, reply.status, reply.code);
    const asks = "asks" in reply ? reply.asks : [];
    const { text, end = "completed" } = "asks" in reply ? {} : reply;
    response.writeHead(200, { "content-type": "text/event-stream" });
    const say = (type: string, more: object = {}) =>
      response.write(
        `data: ${JSON.stringify({ type: `response.${type}`, ...more })}\n\n`,
      );
    say("created", { response: { id: "resp_1", status: "in_progress" } });
    if (text !== undefined) say("output_text.delta", { delta: text });
    for (const { tool: name, arguments: input } of asks) {
      this.#number += 1;
      const id = this.#number;
      const item = {
        type: "function_call",
        id: `fc_${id}`,
        call_id: `call_${id}`,
        namespace: "goober",
        name,
        arguments: "",
        status: "in_progress",
      };
      const whole = { arguments: JSON.stringify(input), status: "completed" };
      say("output_item.added", { item });
      say("output_item.done", { item: { ...item, ...whole } });
    }
    // The engine hangs up when it is over there.
    if (end === "open") return;
    const usage = { input_tokens: 100, output_tokens: 10 };
    const error = { code: "server_error", message: "A canary of OpenAI's." };
    say(end, {
      response: {
        status: end,
        usage,
        ...(end === "failed" && { error }),
        ...(end === "incomplete" && {
          incomplete_details: { reason: "content_filter" },
        }),
      },
    });
    response.end();
  }
}
