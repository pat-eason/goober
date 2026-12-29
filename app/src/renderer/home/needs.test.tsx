import type { UsageToday } from "@goober/protocol";
import { describe, expect, test, vi } from "vitest";
import type { Limits } from "../nav/data/limits.ts";
import type { AgentEntry } from "../nav/data/workspace.ts";
import type { Known, Trouble } from "./needs.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { needOf, needOfThose } = await import("./needs.ts");

const NOT_CHOSEN = { burst_ask: null, daily_stop: null };
const ON_PLAN = {
  burst_ask: { requests: 20 },
  daily_stop: { requests: 300 },
};
/** For agents with a key. */
const limits: Limits = {
  burst_ask: { micro_usd: 2_000_000 },
  daily_stop: { micro_usd: 10_000_000 },
  plan: NOT_CHOSEN,
};
const agent = (id: string, provider = "anthropic") =>
  ({
    id,
    provider,
    model: "any",
    name: { text: id, needs_marking: false },
  }) as unknown as AgentEntry;
const margo = agent("margo");
const finch = agent("finch", "litellm");
const wren = agent("wren", "claude_plan");

/** Nothing is missing here. */
const fine: Known = {
  channels: { all: 1, open: ["c1"] },
  projects: { all: 1, open: 1 },
  agents: { all: 2, open: 2 },
  limits,
  today: { spent_micro_usd: 0, plan_requests: 0 } as UsageToday,
  asked: [margo],
  troubles: new Map(),
  from: ["home"],
};
const need = (change: Partial<Known>) => needOf({ ...fine, ...change });
const none = { all: 0, open: 0 };

test("nothing is said when nothing is missing", () => {
  expect(need({})).toBeUndefined();
  expect(
    need({ limits: { ...limits, burst_ask: "off", daily_stop: "off" } }),
  ).toBe(undefined);
  // What isn't known yet is not said to be missing.
  expect(need({ limits: undefined, today: undefined })).toBeUndefined();
});

test("who is in a session already needs limits and a key, and no more", () => {
  const nothing = { channels: { all: 0, open: [] }, projects: none };
  expect(need(nothing)).toBeDefined();
  expect(needOfThose({ ...fine, ...nothing })).toBeUndefined();
  const troubles = new Map<string, Trouble>([["margo", "no_key"]]);
  expect(needOfThose({ ...fine, troubles })).toEqual(need({ troubles }));
  const unset = { ...limits, burst_ask: null } as const;
  expect(needOfThose({ ...fine, limits: unset })).toEqual(
    need({ limits: unset }),
  );
});

test("what comes first is said first, with the way to it and back", () => {
  const nothing = { channels: { all: 0, open: [] }, projects: none };
  const unset = { ...limits, burst_ask: null, daily_stop: "off" } as const;
  const steps: [Partial<Known>, string, string][] = [
    // The form for a project makes the first channel.
    [
      { ...nothing, agents: none },
      "no_project",
      "#/projects/new-project/any/home",
    ],
    [
      { projects: none, agents: none },
      "no_project",
      "#/projects/new-project/c1/home",
    ],
    [{ agents: none }, "no_agent", "#/agents/new/home"],
    [{ limits: unset }, "limits_not_set", "#/home/limits"],
    [
      { limits: unset, from: ["projects", "new-session", "p1"] },
      "limits_not_set",
      "#/home/limits/projects/new-session/p1",
    ],
  ];
  for (const [change, code, href] of steps)
    expect(need(change)).toMatchObject({ code, href });
});

test("planner_made: whoever has no agent gets one offered, or hears what that needs", () => {
  const nobody = { agents: none, asked: [], from: ["home"] };
  const cases: [Known["offers"], string | undefined, string?][] = [
    // Nobody offers one where a session has begun without an agent.
    [undefined, "no_agent", "#/agents/new/home"],
    [false, "no_agent", "#/agents/new/home"],
    [true, undefined],
    ["no_models", "no_models", "#/home/models"],
    ["no_model", "no_model", "#/agents/new/home"],
  ];
  for (const [offers, code, href] of cases) {
    const said = need({ ...nobody, ...(offers !== undefined && { offers }) });
    expect(said?.code, `${offers}`).toBe(code);
    expect(said?.href, `${offers}`).toBe(href);
  }
  // A project comes before that, and an archive is no reason to make another one.
  expect(need({ ...nobody, offers: true, projects: none })?.code).toBe(
    "no_project",
  );
  expect(need({ agents: { all: 1, open: 0 }, offers: true })?.code).toBe(
    "agents_archived",
  );
  // It is offered, and what it may cost is still asked for.
  const unset = { ...limits, burst_ask: null, daily_stop: null };
  expect(
    need({ ...nobody, offers: true, asked: [margo], limits: unset })?.code,
  ).toBe("limits_not_set");
});

test("only the limits that count for whoever is asked are missed", () => {
  const plan: Limits = { ...NOT_CHOSEN, plan: ON_PLAN };
  expect(need({ asked: [wren] })?.code).toBe("limits_not_set");
  expect(need({ asked: [wren], limits: plan })).toBeUndefined();
  expect(need({ asked: [margo], limits: plan })?.code).toBe("limits_not_set");
  expect(need({ asked: [margo, wren] })?.code).toBe("limits_not_set");
  expect(
    need({ asked: [margo, wren], limits: { ...limits, plan: ON_PLAN } }),
  ).toBeUndefined();
  // Whoever has chosen the others hasn't forgotten it.
  const none: Limits = { ...NOT_CHOSEN, plan: NOT_CHOSEN };
  expect(need({ asked: [wren] })?.title).toContain("for your plan");
  expect(need({ limits: plan })?.title).toContain("for your key");
  for (const asked of [[wren], [margo], [margo, wren]])
    expect(need({ asked, limits: none })?.title).toContain("your limits");
});

test("what is put away can come back", () => {
  const away = { all: 1, open: 0 };
  expect(need({ channels: { all: 1, open: [] }, projects: away })?.code).toBe(
    "channels_archived",
  );
  expect(need({ projects: away })?.code).toBe("projects_closed");
  expect(need({ agents: away })?.code).toBe("agents_archived");
  // Whoever comes from a project in an archived channel can go on there.
  expect(need({ channels: { all: 1, open: [] } })).toBeUndefined();
});

describe("the limit for today", () => {
  const spent = (micro_usd: number) =>
    need({ today: { spent_micro_usd: micro_usd } as UsageToday });

  test("is said when it is reached, and not before", () => {
    expect(spent(9_999_999)).toBeUndefined();
    expect(spent(10_000_000)).toMatchObject({
      code: "daily_stop",
      href: "#/settings/limits/limits.daily_stop",
    });
    expect(spent(10_000_000)?.text).toContain("$10.");
  });

  test("on a plan it is counted in requests, and dollars don't matter", () => {
    const used = (plan_requests: number, asked = [wren]) =>
      need({
        asked,
        limits: { ...limits, plan: ON_PLAN },
        today: { spent_micro_usd: 0, plan_requests } as UsageToday,
      });
    expect(used(299)).toBeUndefined();
    expect(used(300)).toMatchObject({
      code: "daily_stop",
      href: "#/settings/limits/limits.plan.daily_requests",
    });
    expect(used(300)?.text).toContain("300 requests to your plans");
    expect(used(300)?.text).not.toContain("$");
    // Whoever has a key goes on.
    expect(used(300, [margo])).toBeUndefined();
  });
});

describe("an agent who can't answer", () => {
  const trouble = (who: AgentEntry, trouble: Trouble) =>
    need({
      asked: [who],
      limits: { ...limits, plan: ON_PLAN },
      troubles: new Map([[who.id, trouble]]),
    });

  test("is named, with the place where that can be changed", () => {
    expect(trouble(margo, "no_key")).toMatchObject({
      title: expect.stringContaining("margo"),
      text: expect.stringContaining("Anthropic"),
      href: "#/settings/keys/keys.anthropic/home",
      keyless: margo,
    });
    expect(trouble(margo, "price_unknown")?.href).toBe("#/agents/margo");
    for (const each of [
      "no_address",
      "no_key",
      "model_not_chosen",
      "price_unknown",
    ] as const)
      expect(trouble(finch, each)?.href).toBe(trouble(finch, "no_key")?.href);
  });

  test("on a plan is sent to the row of that plan, and never to a key", () => {
    const text = "It isn't signed in.";
    const found = trouble(wren, { code: "plan_away", text });
    expect(found).toMatchObject({
      code: "plan_away",
      href: "#/settings/keys/providers.claude_plan.enabled/home",
    });
    expect(found?.text).toContain(text);
    expect(found?.keyless).toBeUndefined();
    expect(`${found?.title} ${found?.text}`).not.toMatch(/key/i);
  });

  test("matters only when they would be asked", () => {
    const troubles = new Map([[finch.id, "no_key" as const]]);
    expect(need({ troubles })).toBeUndefined();
    expect(need({ asked: [margo, finch], troubles })?.code).toBe("no_key");
  });
});
