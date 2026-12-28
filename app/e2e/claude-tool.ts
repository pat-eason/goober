// The coding tool that answers for a Claude plan, as a script that contacts nobody:
// the one of the engine's own tests. An engine that is built for tests looks for the
// tool nowhere until it is told where, and then only there. So no test finds one
// that is installed.

import {
  chmod,
  copyFile,
  mkdir,
  rename,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import type { ClaudePlanState, Method } from "@goober/protocol";
import type { Goober } from "./goober.ts";

const SCRIPT = join(
  import.meta.dirname,
  "../../crates/goober-engine/tests/fixtures/claude_plan/stand-in.sh",
);

/** What it prints about the sign-in, in the names of the real one. */
function statusOf({ sign_in, plan }: ClaudePlanState): string {
  if (sign_in === "unknown") return "Something else";
  if (sign_in === "none") return JSON.stringify({ loggedIn: false });
  const method = { key: "api_key", other: "third_party" } as const;
  return JSON.stringify({
    loggedIn: true,
    authMethod:
      sign_in === "key" || sign_in === "other" ? method[sign_in] : "claude.ai",
    apiProvider: "firstParty",
    email: "someone@example.com",
    // A plan that Goober has no name for.
    subscriptionType: plan ?? "something_new",
  });
}

/**
 * What it prints for a reply, one after the other, in the names of the real one. A
 * text is for the script itself, which says what it can do.
 */
type Printed = object | `@${string}`;

const INIT = {
  type: "system",
  subtype: "init",
  apiKeySource: "none",
  tools: [],
  mcp_servers: [],
  plugins: [],
  model: "claude-opus-5-6",
  permissionMode: "dontAsk",
};
const said = (event: object) => ({
  type: "stream_event",
  event,
  parent_tool_use_id: null,
});
const piece = (text: string) =>
  said({
    type: "content_block_delta",
    index: 0,
    delta: { type: "text_delta", text },
  });
const spoken = (text: string, more: object = {}) => ({
  type: "assistant",
  parent_tool_use_id: null,
  message: { model: INIT.model, content: [{ type: "text", text }] },
  ...more,
});
const result = (more: object = {}) => ({
  type: "result",
  subtype: "success",
  is_error: false,
  result: "-",
  num_turns: 1,
  ...more,
});
const limit = (resetsAt: number | undefined, info: object) => ({
  type: "rate_limit_event",
  rate_limit_info: { ...info, resetsAt },
});

/** A reply that ends well. `more` comes after its text. */
export const answers = (text: string, ...more: Printed[]): Printed[] => [
  INIT,
  "@read",
  said({ type: "message_start", message: { id: "m" } }),
  piece(text),
  ...more,
  spoken(text),
  said({ type: "message_delta", delta: { stop_reason: "end_turn" } }),
  said({ type: "message_stop" }),
  result(),
];

/** What an agent has where it may read the files of its project. */
export const FILES = ["list_files", "read_file", "search_files"];

/** What a model asks of Goober: one of its tools, and what that is to do. */
export interface Asks {
  tool: string;
  arguments: object;
}

/** It asks Goober for something, or tells it something. */
const asksGoober = (request_id: string, message: object) => ({
  type: "control_request",
  request_id,
  request: {
    subtype: "mcp_message",
    server_name: "goober",
    message: { jsonrpc: "2.0", ...message },
  },
});

/**
 * A reply of an agent that has these tools. It asks for one thing after the other, each
 * in an answer of its own, and says something once it has all of them. In the order in
 * which the real one does it, so it waits for ever when Goober doesn't.
 */
export function looks(
  tools: readonly string[],
  asks: readonly Asks[],
  text: string,
): Printed[] {
  const nameOf = (tool: string) => `mcp__goober__${tool}`;
  const about = { protocolVersion: "2025-11-25", capabilities: {} };
  const clientInfo = { name: "the-program", version: "2.1.358" };
  const rounds = asks.flatMap(({ tool, arguments: input }, at) => {
    const id = `toolu_${at}`;
    const block = { type: "tool_use", id, name: nameOf(tool), input: {} };
    const params = {
      name: tool,
      arguments: input,
      _meta: { "claudecode/toolUseId": id },
    };
    const message = { id: at + 2, method: "tools/call", params };
    const result = { type: "tool_result", tool_use_id: id, content: "-" };
    return [
      said({ type: "message_start", message: { id: `m${at}` } }),
      said({ type: "content_block_start", index: 0, content_block: block }),
      said({
        type: "content_block_delta",
        index: 0,
        delta: {
          type: "input_json_delta",
          partial_json: JSON.stringify(input),
        },
      }),
      {
        type: "assistant",
        parent_tool_use_id: null,
        message: { model: INIT.model, content: [{ ...block, input }] },
      },
      said({ type: "content_block_stop", index: 0 }),
      asksGoober(`c-${id}`, message),
      said({
        type: "message_delta",
        delta: { stop_reason: "tool_use" },
        usage: { output_tokens: 4 },
      }),
      said({ type: "message_stop" }),
      "@read",
      {
        type: "user",
        parent_tool_use_id: null,
        message: { role: "user", content: [result] },
      },
    ] satisfies Printed[];
  });
  const [, , ...answer] = answers(text);
  return [
    "@read",
    asksGoober("q0", {
      id: 0,
      method: "initialize",
      params: { ...about, clientInfo },
    }),
    "@read",
    asksGoober("q1", { method: "notifications/initialized" }),
    "@read",
    asksGoober("q2", { id: 1, method: "tools/list" }),
    "@read",
    {
      type: "control_response",
      response: {
        subtype: "success",
        request_id: "init",
        response: { commands: [] },
      },
    },
    // The conversation. It says only after that how it is set up.
    "@read",
    {
      ...INIT,
      tools: tools.map(nameOf),
      mcp_servers: [{ name: "goober", status: "connected", source: "sdk" }],
    },
    ...rounds,
    ...answer,
  ];
}

/** Nothing is left of the plan, and maybe it is known until when. */
export const usedUp = (resetsAt?: number): Printed[] => [
  INIT,
  "@read",
  limit(resetsAt, { status: "rejected" }),
  spoken("You've hit your limit", { error: "rate_limit" }),
  result({ is_error: true }),
];

/** From here on usage credits pay, and not the plan. */
export const withCredits = (resetsAt?: number): Printed =>
  limit(resetsAt, { status: "allowed", isUsingOverage: true });

/** It says that a key pays, after it was given the conversation. */
export const paidByKey = (): Printed[] => [
  "@read",
  { ...INIT, apiKeySource: "ANTHROPIC_API_KEY" },
  ...answers("Too late.").slice(2),
];

export class ClaudeTool {
  readonly #goober: Goober;
  readonly #home: string;
  #replies = 0;

  constructor(goober: Goober) {
    this.#goober = goober;
    this.#home = join(goober.dir, "claude-plan");
  }

  /** From now on the engine finds this. Whether a plan is used up isn't here. */
  async is(state: ClaudePlanState): Promise<void> {
    const { tool, version, oldest } = state;
    const at = (...parts: string[]) => join(this.#home, ...parts);
    const [folder, program] = [at("bin"), at("first/claude")];
    for (const each of [folder, at("first"), at("say/replies")])
      await mkdir(each, { recursive: true, mode: 0o755 });
    await rm(join(folder, "claude"), { force: true });
    if (tool !== "missing") {
      const printed = tool === "silent" ? "" : `${version ?? oldest} (Name)\n`;
      await this.#put(at("say/version"), printed);
      await this.#put(at("say/status"), statusOf(state));
      await copyFile(SCRIPT, program);
      // Others on this Mac could change that one.
      await chmod(program, tool === "not_safe" ? 0o777 : 0o755);
      await symlink(program, join(folder, "claude"));
    }
    // Only an engine for tests has this one.
    const outcome = await this.#goober.call("fake.claude_plan" as Method, {
      folders: [folder],
      signed: tool === "not_original",
    });
    if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  }

  /** What it prints for the next reply, after those that were given before. */
  async reply(printed: string | Printed[]): Promise<void> {
    const lines = typeof printed === "string" ? answers(printed) : printed;
    this.#replies += 1;
    const name = `${this.#replies}`.padStart(4, "0");
    await this.#put(
      join(this.#home, "say/replies", name),
      lines
        .map((it) => `${typeof it === "string" ? it : JSON.stringify(it)}\n`)
        .join(""),
    );
  }

  /** What waits for this with `@wait` goes on. */
  async go(name: string): Promise<void> {
    await this.#put(join(this.#home, "say", name), "");
  }

  /** In one step, because it may be reading. */
  async #put(place: string, text: string): Promise<void> {
    // Beside the others it would be taken for a reply.
    const next = join(this.#home, "next");
    await writeFile(next, text);
    await rename(next, place);
  }
}
