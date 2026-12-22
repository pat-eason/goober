import { expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";
import { type Joined, stillTrue } from "./joined.ts";

vi.mock("../../nav/data/workspace.ts", () => ({
  listen: () => {},
  readAll: () => new Map(),
}));

const joined = (agent: string, provider: string, session = "s"): Joined => ({
  session,
  agent,
  change: { provider, before: ["anthropic"] },
});
const event = (kind: string, data = {}, entity_id = "s") =>
  ({ push: "event", kind, data, entity_id }) as unknown as Delivery;
const asked = (agent_id: string, thread_id: string | null = null) =>
  event("turn.started", { session_id: "s", thread_id, agent_id }, "m");

const PROVIDERS = new Map([
  ["ada", "openai"],
  ["finch", "fireworks"],
  ["margo", "anthropic"],
  ["otis", "openai"],
]);
const after = (
  all: readonly Joined[],
  message: Delivery,
  providers = PROVIDERS,
  archived = false,
) =>
  stillTrue(all, message, (id) => {
    const provider = providers.get(id);
    return provider === undefined ? undefined : { provider, archived };
  });

test("it is over once the provider has had what was said", () => {
  const all = [joined("ada", "openai"), joined("ada", "openai", "other")];
  const [, other] = all;
  expect(after(all, asked("ada"))).toEqual([other]);
  // In a thread the agent gets what was said before that as well.
  expect(after(all, asked("ada", "t"))).toEqual([other]);
  // Another agent of the same provider.
  expect(after(all, asked("otis"))).toEqual([other]);
  expect(after(all, event("session.purged"))).toEqual([other]);
  // Nobody can tell what was missed.
  expect(after(all, { push: "resync_required" } as Delivery)).toEqual([]);
});

test("it is over when the agent is asked through another one, or not at all", () => {
  const all = [joined("ada", "openai")];
  const change = event("agent.updated", {}, "ada");
  expect(after(all, change)).toEqual(all);
  expect(after(all, change, new Map([["ada", "anthropic"]]))).toEqual([]);
  expect(after(all, change, PROVIDERS, true)).toEqual([]);
  // One that was made a moment ago isn't known yet.
  expect(after(all, change, new Map())).toEqual(all);
});

test("until then it stays, and says who has had it by now", () => {
  const all = [joined("ada", "openai")];
  expect(after(all, asked("margo"))).toEqual(all);
  expect(after(all, event("message.queued", { session_id: "s" }))).toEqual(all);
  expect(after(all, asked("finch"))).toEqual([
    {
      session: "s",
      agent: "ada",
      change: { provider: "openai", before: ["anthropic", "fireworks"] },
    },
  ]);
});
