import type { AgentReading } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { World } from "./newcomers.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { newlyReadable } = await import("./newcomers.ts");

/** Margo is in Pond through its channel, and Finch is nowhere. */
function world(
  {
    margo = "anthropic",
    reads = "on" as AgentReading,
    state = "open" as "open" | "closed",
    own = [] as string[],
    others = {} as Record<string, string>,
  } = {},
  session?: { agents: string[]; state: "open" | "closed" },
): World {
  const agents = { margo, finch: "fireworks", ...others };
  const project = (id: string, channel_id: string) => ({
    id,
    name: { text: id },
    channel_id,
    agents: own,
    state,
    agent_reading: reads,
  });
  return {
    projects: new Map([
      ["pond", project("pond", "growth")],
      ["harbor", project("harbor", "ops")],
    ]),
    channels: new Map([
      ["growth", { agents: ["margo"] }],
      ["ops", { agents: [] }],
    ]),
    sessions: new Map(
      session ? [["s", { project_id: "pond", ...session }]] : [],
    ),
    agents: new Map(
      Object.entries(agents).map(([id, provider]) => [
        id,
        { provider, archived: id.startsWith("old") },
      ]),
    ),
  };
}

const ids = (...all: Parameters<typeof newlyReadable>) =>
  newlyReadable(...all).map(({ id }) => id);
const pond = { project: "pond" };

test("somebody who joins with a new company gets to read, with a key as well", () => {
  for (const provider of ["fireworks", "openai", "litellm", "chatgpt"]) {
    expect(ids(world(), { ids: ["finch"], provider }, pond)).toEqual(["pond"]);
    // Also one that isn't made yet.
    expect(ids(world(), { provider }, pond)).toEqual(["pond"]);
    expect(ids(world(), { provider }, { channel: "growth" })).toEqual(["pond"]);
  }
  expect(ids(world(), { provider: undefined }, pond)).toEqual([]);
  expect(ids(world(), { provider: "openai" }, "nowhere")).toEqual([]);
});

test("nothing is new without a yes, or in a project that is closed", () => {
  const openai = { provider: "openai" };
  for (const reads of ["off", "not_told"] as const)
    expect(ids(world({ reads }), openai, pond)).toEqual([]);
  expect(ids(world({ state: "closed" }), openai, pond)).toEqual([]);
});

test("a company that has somebody in the project had access before", () => {
  const anthropic = { ids: ["finch"], provider: "anthropic" };
  expect(ids(world(), anthropic, pond)).toEqual([]);
  // A key and a plan of the same company.
  expect(ids(world(), { provider: "claude_plan" }, pond)).toEqual([]);
  expect(
    ids(world({ margo: "claude_plan" }), { provider: "anthropic" }, pond),
  ).toEqual([]);
  // Wherever that somebody is in it: in the project itself, or in a session.
  const openai = { provider: "openai" };
  const others = { rook: "openai" };
  expect(ids(world({ others }), openai, pond)).toEqual(["pond"]);
  expect(ids(world({ others, own: ["rook"] }), openai, pond)).toEqual([]);
  const session = (state: "open" | "closed") =>
    world({ others }, { agents: ["rook"], state });
  expect(ids(session("open"), openai, pond)).toEqual([]);
  expect(ids(session("closed"), openai, pond)).toEqual(["pond"]);
  // An archived one reads nothing.
  const gone = world({ others: { oldie: "openai" }, own: ["oldie"] });
  expect(ids(gone, openai, pond)).toEqual(["pond"]);
});

test("with a ChatGPT plan OpenAI may learn from it, and with a key it may not", () => {
  const keys = world({ margo: "openai" });
  expect(ids(keys, { provider: "chatgpt" }, pond)).toEqual(["pond"]);
  const plan = world({ margo: "chatgpt" });
  expect(ids(plan, { provider: "openai" }, pond)).toEqual([]);
  expect(ids(plan, { provider: "chatgpt" }, pond)).toEqual([]);
});

test("another provider counts wherever the agent is, and by what it had before", () => {
  const margo = (provider: string) => ({ ids: ["margo"], provider });
  expect(ids(world(), margo("openai"), "everywhere")).toEqual(["pond"]);
  expect(ids(world(), margo("claude_plan"), "everywhere")).toEqual([]);
  expect(
    ids(world({ margo: "openai" }), margo("chatgpt"), "everywhere"),
  ).toEqual(["pond"]);
  const both = world({ own: ["margo"] });
  expect(ids(both, margo("openai"), "everywhere")).toEqual(["pond", "harbor"]);
  const finch = { ids: ["finch"], provider: "openai" };
  expect(ids(world(), finch, "everywhere")).toEqual([]);
});

test("somebody who has just joined doesn't make its own company an old one", () => {
  const joined = world({}, { agents: ["margo", "finch"], state: "open" });
  const finch = { ids: ["finch"], provider: "fireworks" };
  expect(ids(joined, finch, { nowIn: "pond" })).toEqual(["pond"]);
  expect(ids(joined, finch, pond)).toEqual([]);
  const margo = { ids: ["finch"], provider: "anthropic" };
  expect(ids(joined, margo, { nowIn: "pond" })).toEqual([]);
});
