// Stands between an app and the real engine. Everything goes through as it is, but
// for what a test wants to be otherwise: a call that fails for a while, or an answer
// that the real engine gives only for a moment.

import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import type { Method, Outcome, Push, Request } from "@goober/protocol";
import { Connection } from "../src/main/engine/connection.ts";
import { decodeJson, encodeJson } from "../src/main/engine/frames.ts";
import { readRunDir } from "../src/main/engine/run-dir.ts";
import {
  type Client,
  StubEngine,
  tempDir,
} from "../src/main/engine/testing/stub-engine.ts";
import { Goober, TEST_ENGINE } from "./goober.ts";
import { Workspace } from "./workspace.ts";

type Params = Record<string, unknown>;
type Instead = { error: string } | { result: unknown };

/**
 * An engine that hears these can look for the gh of whoever runs the test, and ask
 * GitHub with their account. So none of them ever gets to one from here.
 */
const isForGitHub = (method: string): boolean =>
  method.startsWith("pr.") || method === "project.set_pr_status";

export class Between {
  /** The same workspace, seen by an app that has this in between. */
  readonly ws: Workspace;
  /** Answers in place of the engine. Undefined leaves it to the engine. */
  instead: (method: Method, params: Params) => Instead | undefined = () =>
    undefined;
  /** What `instead` has comes when this is over. The answer is made only then. */
  later: (method: Method) => Promise<void> | undefined = () => undefined;
  /** What the app gets for the result of the engine. */
  changed: (method: Method, result: unknown) => unknown = (_, result) => result;
  readonly #real: Workspace;
  readonly #lines = new Map<Client, Promise<Connection>>();
  readonly #asked = new Map<Client, Map<number, Method>>();
  /** Everything that the app has asked for, in that order. */
  readonly calls: { method: Method; params: Params }[] = [];
  #stub!: StubEngine;

  /**
   * Ends the app of `ws` and starts another one. That asks for a lot before it is
   * there, so what has to be otherwise from the start on is given here.
   */
  static async start(
    ws: Workspace,
    changed?: Between["changed"],
  ): Promise<Between> {
    await ws.goober.close();
    const goober = new Goober(await tempDir());
    await mkdir(join(goober.dir, "home"));
    const between = new Between(ws, new Workspace(goober, ws.folders));
    if (changed) between.changed = changed;
    between.#stub = await StubEngine.start(goober.dir, {
      request: (client, request) => void between.#pass(client, request),
    });
    await goober.launch({ engine: TEST_ENGINE });
    return between;
  }

  private constructor(real: Workspace, ws: Workspace) {
    this.#real = real;
    this.ws = ws;
  }

  /** How often the app has asked for this. */
  asked(method: Method): number {
    return this.calls.filter((call) => call.method === method).length;
  }

  /** Tell the app that this happened. */
  tell(push: Push): void {
    for (const follower of this.#stub.followers()) follower.push(push);
  }

  async end(): Promise<void> {
    await this.ws.goober.close();
    for (const line of this.#lines.values()) (await line).destroy();
    await this.#stub.stop();
    await this.ws.goober.end();
  }

  async #pass(client: Client, request: Request): Promise<void> {
    const { id, params } = request;
    const method = request.method as Method;
    this.calls.push({ method, params: params as Params });
    await this.later(method);
    const instead =
      this.instead(method, params as Params) ??
      (isForGitHub(method) ? { error: "not_in_a_test" } : undefined);
    if (instead !== undefined)
      return "error" in instead
        ? client.fail(id, instead.error)
        : client.answer(id, instead.result);
    const line = this.#lines.get(client) ?? this.#open(client);
    this.#lines.set(client, line);
    this.#asked.get(client)?.set(id, method);
    (await line).send(encodeJson(request));
  }

  /** Each connection of the app has one of its own to the engine. */
  async #open(client: Client): Promise<Connection> {
    const asked = new Map<number, Method>();
    this.#asked.set(client, asked);
    const address = await readRunDir(this.#real.goober.dir);
    if (address === undefined) throw new Error("there is no engine");
    const line = await Connection.open(address, { channel: "control" }, 60_000);
    client.socket.once("close", () => line.destroy());
    line.listen({
      frame: ({ payload }) => {
        const message = decodeJson(payload) as { id?: number } & Outcome;
        const method = asked.get(message.id ?? 0);
        if (method !== undefined && "result" in message)
          message.result = this.changed(method, message.result);
        client.socket.write(encodeJson(message));
      },
      closed: () => client.socket.destroy(),
    });
    return line;
  }
}
