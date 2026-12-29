import type { ClaudePlanState, SignInState } from "@goober/protocol";
import { describe, expect, test, vi } from "vitest";
import type { KnownModels } from "./model-names.ts";
import type { Chosen, Offer } from "./offer.ts";
import type { Facts, Way } from "./places.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const {
  choicesOf,
  claudeFact,
  inUse,
  isSettled,
  isWayTo,
  mainOf,
  placeOfProvider,
} = await import("./places.ts");
const words = await import("./place-words.ts");
const { chatGptFact } = await import("./place-facts.ts");
const { groupsOf, sourcesOf, useUsual, wrongModel } = await import(
  "./offer.ts"
);
const { noteChosen, usualOf } = await import("./first-place.ts");

const NOTHING: Facts = {
  claude_plan: { is: "away", why: "missing", chosen: false },
  chatgpt: { is: "away", why: "signed_out", chosen: false },
  keys: { is: "away", why: "no_key", chosen: false },
  litellm: { is: "away", why: "no_address", chosen: false },
};
const ON_MAX = {
  is: "ready",
  plan: "max",
  used_up: null,
  chosen: true,
} as const;
const A_KEY = { is: "ready", companies: ["openai"], chosen: true } as const;
const A_PROXY = {
  is: "ready",
  address: "localhost:4000",
  models: 2,
  chosen: true,
} as const;

describe("the four places", () => {
  const main = (facts: Partial<Facts>) =>
    mainOf(choicesOf({ ...NOTHING, ...facts }));

  test("the button that stands out is at the first that is ready", () => {
    const ready = { ...ON_MAX, chosen: false };
    expect(main({ claude_plan: ready })).toBe("claude_plan");
    expect(main({ keys: A_KEY })).toBe("keys");
    expect(main({ claude_plan: ready, keys: A_KEY })).toBe("claude_plan");
  });

  test("with none ready it is at the first that Goober can finish", () => {
    // How to get the tool is a page in the browser.
    expect(main({})).toBe("chatgpt");
    const signedOut = { is: "away", why: "signed_out", chosen: false } as const;
    expect(main({ claude_plan: signedOut })).toBe("claude_plan");
  });

  test("it waits for those that come before it, so that it never moves", () => {
    const looking = { is: "looking", chosen: false } as const;
    expect(main({ claude_plan: looking, keys: A_KEY })).toBeUndefined();
    expect(main({ claude_plan: looking })).toBeUndefined();
    expect(main({ claude_plan: { ...ON_MAX }, keys: looking })).toBe(
      "claude_plan",
    );
  });

  test("a company's models need its own key, and a plan has to be chosen", () => {
    const isWay = (facts: Partial<Facts>, provider: string) =>
      isWayTo({ ...NOTHING, ...facts }, provider);
    expect(isWay({ keys: A_KEY }, "openai")).toBe(true);
    expect(isWay({ keys: A_KEY }, "anthropic")).toBe(false);
    expect(isWay({}, "openai")).toBe(false);
    expect(isWay({ claude_plan: ON_MAX }, "claude_plan")).toBe(true);
    const off = { ...ON_MAX, chosen: false };
    expect(isWay({ claude_plan: off }, "claude_plan")).toBe(false);
    expect(isWay({ litellm: A_PROXY }, "litellm")).toBe(true);
    // Until it is known nobody is told that there is none.
    const looking = { is: "looking", chosen: false } as const;
    expect(isWay({ claude_plan: looking }, "claude_plan")).toBe(true);
  });

  test("agents can use what is chosen and there", () => {
    expect(inUse(NOTHING)).toEqual([]);
    expect(
      inUse({ ...NOTHING, claude_plan: { ...ON_MAX, chosen: false } }),
    ).toEqual([]);
    expect(
      inUse({ ...NOTHING, claude_plan: { ...ON_MAX }, keys: A_KEY }),
    ).toEqual(["claude_plan", "keys"]);
    // It was there when the user chose it, and is only looked for again.
    expect(
      inUse({ ...NOTHING, claude_plan: { is: "looking", chosen: true } }),
    ).toEqual(["claude_plan"]);
  });

  test("a new agent begins with a plan, and with the one set up last", () => {
    expect(usualOf([])).toBeUndefined();
    expect(usualOf(["claude_plan", "chatgpt"])).toBe("claude_plan");
    noteChosen("chatgpt");
    expect(usualOf(["claude_plan", "chatgpt", "keys"])).toBe("chatgpt");
    noteChosen("claude_plan");
    expect(usualOf(["claude_plan", "chatgpt"])).toBe("claude_plan");
    // A key costs money for every reply, also when it came last.
    noteChosen("keys");
    expect(usualOf(["claude_plan", "keys"])).toBe("claude_plan");
    expect(usualOf(["keys", "litellm"])).toBe("keys");
    noteChosen("litellm");
    expect(usualOf(["keys", "litellm"])).toBe("litellm");
    // One that isn't used any more says nothing.
    expect(usualOf(["keys"])).toBe("keys");
  });

  test("each provider belongs to one of them", () => {
    expect(
      ["claude_plan", "chatgpt", "anthropic", "openai", "litellm"].map(
        placeOfProvider,
      ),
    ).toEqual(["claude_plan", "chatgpt", "keys", "keys", "litellm"]);
  });
});

describe("what the tool says", () => {
  const said: ClaudePlanState = {
    enabled: false,
    tool: "ready",
    version: "2.1.358",
    oldest: "2.1.300",
    sign_in: "plan",
    plan: "team",
    used_up: null,
  };
  const fact = (change: Partial<ClaudePlanState>) =>
    claudeFact({ ...said, ...change }, false);
  const why = (change: Partial<ClaudePlanState>) => {
    const it = fact(change);
    return it.is === "away" ? it.why : it.is;
  };

  test("only a sign-in with a plan is one", () => {
    expect(fact({})).toEqual({
      is: "ready",
      plan: "team",
      used_up: null,
      chosen: false,
    });
    expect(why({ sign_in: "none" })).toBe("signed_out");
    expect(why({ sign_in: "key" })).toBe("pays_with_key");
    expect(why({ sign_in: "other" })).toBe("other_sign_in");
    expect(why({ sign_in: "unknown" })).toBe("unclear");
    expect(why({ sign_in: null })).toBe("unclear");
  });

  test("a tool that can't be asked says which way out there is", () => {
    const ways = {
      missing: "get",
      too_old: "update",
      not_original: "install",
      not_safe: "install",
    } as const;
    for (const [tool, way] of Object.entries(ways) as [
      keyof typeof ways,
      Way,
    ][]) {
      const claude_plan = fact({ tool, sign_in: null });
      expect(claude_plan).toMatchObject({ is: "away", why: tool });
      expect(choicesOf({ ...NOTHING, claude_plan })[0]?.way).toBe(way);
    }
    expect(why({ tool: "silent", sign_in: null })).toBe("unclear");
    expect(claudeFact("failed", true)).toMatchObject({ why: "unclear" });
    expect(claudeFact(undefined, true)).toEqual({
      is: "looking",
      chosen: true,
    });
  });
});

describe("what is said about them", () => {
  test("nothing promises that a plan costs nothing or is allowed", () => {
    const states = [
      NOTHING,
      { ...NOTHING, claude_plan: ON_MAX, keys: A_KEY, litellm: A_PROXY },
    ];
    const all = states.flatMap((facts) => [
      ...Object.values(words.paysWords(facts)),
      ...Object.values(words.foundWords(facts)).map((it) => it?.text ?? ""),
    ]);
    const text = [
      ...all,
      ...Object.values(words.WAY_WORDS),
      ...Object.values(words.PLACE_NAMES),
      ...Object.values(words.USAGE_CREDITS),
      ...["chatgpt_unreachable", "plan_limits_not_set", undefined].map(
        (code) => words.unlistedWords(code).text,
      ),
      words.creditsCost(true),
      words.STORES,
    ].join("\n");
    expect(text).not.toMatch(
      /\bfree\b|no extra|provider|OAuth|\bCLI\b|headless|quota|allow|support|permit|sign in with (your )?Claude/i,
    );
  });

  test("what isn't there is on the button, and is not said twice", () => {
    const { keys, litellm, chatgpt, claude_plan } = words.foundWords(NOTHING);
    expect([keys, litellm, chatgpt]).toEqual([undefined, undefined, undefined]);
    expect(claude_plan?.isSoft).toBe(true);
  });

  test("a plan that Goober doesn't know by name is still theirs", () => {
    const said = (plan: string | null) =>
      words.foundWords({
        ...NOTHING,
        claude_plan: { ...ON_MAX, plan: plan as "max" | null },
      }).claude_plan?.text;
    expect(said("ultra")).toBe(
      "Claude Code is signed in with your Ultra plan.",
    );
    for (const plan of [null, "something_new"])
      expect(said(plan)).toBe("Claude Code is signed in with your plan.");
  });

  test("not signed by its maker and not safe to start are two things", () => {
    const said = (why: "not_original" | "not_safe") =>
      words.foundWords({
        ...NOTHING,
        claude_plan: { is: "away", why, chosen: false },
      }).claude_plan?.text;
    expect(said("not_original")).toContain("isn't signed by Anthropic");
    expect(said("not_safe")).toContain("Somebody else on this Mac can change");
  });

  test("used up is said with a time only if one came with it", () => {
    const at = (used_up: ClaudePlanState["used_up"]) => {
      const facts = { ...NOTHING, claude_plan: { ...ON_MAX, used_up } };
      const found = words.foundWords(facts).claude_plan;
      // All is well with the sign-in, and the check mark stands beside that.
      expect(found?.text).toBe("Claude Code is signed in with your Max plan.");
      return [found?.but, words.countsWords(facts, "claude_plan")];
    };
    expect(at({ resets_at: null, credits: "no" })).toEqual([
      "It is used up for now.",
      "It is used up for now.",
    ]);
    const [inARow, beside] = at({
      resets_at: Date.now() + 60_000,
      credits: "allowed",
    });
    expect(inARow).toMatch(
      /^It is used up until .*\d:\d\d [AP]M\. Sessions in which you said yes use your usage credits\.$/,
    );
    expect(beside).toMatch(/^It is used up until .*\d:\d\d [AP]M\.$/);
    // Nobody has asked since then.
    expect(at({ resets_at: Date.now() - 60_000, credits: "no" })).toEqual([
      undefined,
      words.COUNTS,
    ]);
    // Goober only knows this of the one plan.
    expect(words.countsWords(NOTHING, "chatgpt")).toBe(words.COUNTS);
  });

  test("a plan in trouble says which, and one in use says nothing", () => {
    const { planAway } = words;
    expect(planAway(NOTHING, "claude_plan")?.code).toBe("plan_off");
    const facts: Facts = {
      ...NOTHING,
      claude_plan: { is: "away", why: "signed_out", chosen: true },
    };
    expect(planAway(facts, "claude_plan")).toEqual({
      code: "plan_away",
      text: "Claude Code isn't signed in.",
      label: "Sign in",
    });
    // What only the maker of the tool can do is no button on Home.
    const old: Facts = {
      ...NOTHING,
      claude_plan: { is: "away", why: "too_old", chosen: true },
    };
    expect(planAway(old, "claude_plan")?.label).toBeUndefined();
    expect(planAway(facts, "chatgpt")?.text).toBe(
      "Goober isn't signed in there.",
    );
    const off = { is: "ready", account: null, chosen: false } as const;
    expect(planAway({ ...facts, chatgpt: off }, "chatgpt")?.code).toBe(
      "plan_off",
    );
    const looking = { is: "looking", chosen: false } as const;
    expect(planAway({ ...facts, chatgpt: looking }, "chatgpt")).toBeUndefined();
    expect(
      planAway({ ...NOTHING, claude_plan: ON_MAX }, "claude_plan"),
    ).toBeUndefined();
  });

  test("the sign-in with ChatGPT is the choice as well", () => {
    const state: SignInState = {
      phase: "signed_in",
      account: "Sam Rivera",
      again: null,
      notice: null,
      signed_out: null,
      error: null,
      provider_code: null,
    };
    const fact = (change: Partial<SignInState>, isOn = true) =>
      chatGptFact({ ...state, ...change }, isOn, true);
    expect(fact({})).toMatchObject({ is: "ready", chosen: true });
    expect(fact({}, false)).toMatchObject({ is: "ready", chosen: false });
    // The setting is on from the beginning, and that is nobody's choice.
    expect(fact({ phase: "signed_out", account: null }).chosen).toBe(false);
    expect(fact({ phase: "waiting", account: null }).chosen).toBe(false);
    const looking = { is: "looking", chosen: false };
    expect(chatGptFact(undefined, true, true)).toEqual(looking);
    expect(chatGptFact(state, true, undefined)).toEqual(looking);
    // Somebody can be signed in, and the engine has no use for it yet.
    expect(chatGptFact(state, true, false)).toEqual({
      is: "absent",
      chosen: false,
    });
  });

  test("a plan that the engine can't use is nowhere, whatever is chosen", () => {
    const { whereFrom, foundWords, planAway } = words;
    const absent = { is: "absent", chosen: false } as const;
    expect(claudeFact("absent", true)).toEqual(absent);
    const without = { ...NOTHING, chatgpt: absent };
    const ids = (facts: Facts) => choicesOf(facts).map(({ id }) => id);
    expect(ids(NOTHING)).toEqual(["claude_plan", "chatgpt", "keys", "litellm"]);
    expect(ids(without)).toEqual(["claude_plan", "keys", "litellm"]);
    expect(ids({ ...without, claude_plan: absent })).toEqual([
      "keys",
      "litellm",
    ]);
    // The button that stands out is at one that is there.
    expect(mainOf(choicesOf(without))).toBe("keys");
    expect(inUse(without)).toEqual([]);
    expect(isSettled({ ...without, keys: A_KEY })).toBe(true);
    expect(foundWords(without).chatgpt).toBeUndefined();
    expect(planAway(without, "chatgpt")).toBeUndefined();
    expect(whereFrom(NOTHING)).toContain("Claude or ChatGPT plan, an API key");
    expect(whereFrom(without)).toContain("Your Claude plan, an API key");
    expect(whereFrom({ ...without, claude_plan: absent })).toBe(
      "An API key, or a LiteLLM of your own.",
    );
  });

  test("those in use are named in a sentence", () => {
    const facts = { ...NOTHING, claude_plan: ON_MAX, keys: A_KEY };
    expect(words.sayPlaces(facts, inUse(facts))).toBe(
      "Your Claude plan and your OpenAI key",
    );
  });
});

describe("the models to pick from", () => {
  const model = (id: string, usual = false, isPriced = true) => ({
    id,
    name: id.toUpperCase(),
    usual,
    as_of: "2026-12-15",
    rates: isPriced ? ({ input: 1, output: 1 } as never) : null,
  });
  const known: KnownModels = {
    claude_plan: [model("sonnet", true, false), model("opus", false, false)],
    chatgpt: [model("sol", true, false)],
    anthropic: [model("sonnet-5"), model("opus-5", true)],
    openai: [model("sol", true), model("luna")],
    fireworks: [model("glm", true)],
  };
  const offer = (facts: Partial<Facts>, proxied: string[] = []): Offer => ({
    known,
    facts: { ...NOTHING, ...facts },
    proxied,
  });
  const at = (provider: Chosen["provider"], model: string): Chosen => ({
    provider,
    model,
    other: false,
  });
  const other: Chosen = { provider: "openai", model: "", other: true };
  const names = (facts: Partial<Facts>, chosen = other, proxied?: string[]) =>
    groupsOf(offer(facts, proxied), chosen).groups.map(({ name }) => name);

  test("one group for each place in use, in the order of the places", () => {
    expect(
      names(
        {
          claude_plan: ON_MAX,
          chatgpt: { is: "ready", account: null, chosen: true },
          keys: { ...A_KEY, companies: ["anthropic", "openai"] },
          litellm: A_PROXY,
        },
        other,
        ["coder"],
      ),
    ).toEqual([
      "Your Claude plan",
      "Your ChatGPT plan",
      "Your Anthropic key",
      "Your OpenAI key",
      "Your LiteLLM",
    ]);
    // Found is not chosen.
    expect(
      names({ claude_plan: { ...ON_MAX, chosen: false }, keys: A_KEY }),
    ).toEqual(["Your OpenAI key"]);
  });

  test("a place that can't be used is there and closed", () => {
    const { groups } = groupsOf(
      offer({
        claude_plan: { is: "away", why: "signed_out", chosen: true },
        keys: A_KEY,
      }),
      other,
    );
    expect(groups[0]).toMatchObject({
      closed: "Claude Code isn't signed in.",
      models: [],
      first: [],
    });
    expect(groups[1]?.closed).toBeUndefined();
  });

  describe("on ChatGPT, whose list comes with the sign-in", () => {
    const facts: Partial<Facts> = {
      chatgpt: { is: "ready", account: null, chosen: true },
    };
    const listed = (models: string[], missing?: string): Offer => ({
      ...offer(facts),
      known: {
        ...known,
        chatgpt: models.map((id) => model(id, false, false)),
      },
      missing: missing === undefined ? {} : { chatgpt: missing },
    });
    const usual = (value: Offer) => useUsual({ state: "answered", value });

    test("the first is chosen, because OpenAI says of none that it is the usual one", () => {
      expect(usual(listed(["sol", "luna"]))).toEqual(at("chatgpt", "sol"));
      const [group] = groupsOf(listed(["sol", "luna"]), other).groups;
      expect(group?.first.map(({ id, usual }) => [id, usual])).toEqual([
        ["sol", false],
        ["luna", false],
      ]);
      expect(group?.unlisted).toBeUndefined();
      // A company always has one, and Goober doesn't make one up.
      const keys = offer({ keys: { ...A_KEY, companies: ["anthropic"] } });
      expect(usual(keys)).toEqual(at("anthropic", "opus-5"));
    });

    test("without the list it takes one by its id, and says that it isn't there", () => {
      expect(usual(listed([]))).toEqual({
        provider: "chatgpt",
        model: "",
        other: true,
      });
      const said = (missing?: string) =>
        groupsOf(listed([], missing), other).groups[0]?.unlisted;
      expect(said()?.text).toBe(
        "The list of its models isn't here yet. You can enter a model by its id below.",
      );
      // A later engine can have a reason that this app doesn't know.
      expect(said("something_new")).toEqual(said());
      expect(said("chatgpt_unreachable")?.text).toContain("couldn't reach");
      expect(said("chatgpt_unreachable")?.next).toBe("again");
      expect(said("plan_limits_not_set")?.next).toBe("limits");
      expect(said("chatgpt_not_eligible")?.next).toBe("row");
      expect(sourcesOf(listed([]))[0]).toEqual([
        "chatgpt",
        "Your ChatGPT plan",
      ]);
    });

    test("while OpenAI is asked there is nothing to do, and no id to enter", () => {
      const coming: Offer = {
        ...listed([], "chatgpt_not_asked"),
        isComing: true,
      };
      const none = { provider: "chatgpt", model: "", other: false } as const;
      expect(usual(coming)).toEqual(none);
      expect(groupsOf(coming, none).groups[0]?.unlisted).toEqual({
        text: "Getting the list of its models from OpenAI.",
      });
      const now = { state: "answered", value: coming } as const;
      expect(wrongModel(none, now)).toMatch(/still getting the list/);
      // Somebody who enters one, or takes one from elsewhere, doesn't wait.
      expect(wrongModel({ ...none, other: true }, now)).toMatch(/id/);
      expect(wrongModel(at("openai", ""), now)).toBe("Pick one of the models.");
    });

    test("a plan that OpenAI keeps shut is no place for a new agent, unless there is no other", () => {
      const beside = (keys: Facts["keys"], code: string): Offer => {
        const { facts, ...more } = listed([], code);
        return { ...more, facts: { ...facts, keys } };
      };
      const [there, not] = [A_KEY, NOTHING.keys];
      const [no, never] = ["chatgpt_not_eligible", "chatgpt_not_allowed"];
      expect(usual(beside(there, no))?.provider).toBe("openai");
      expect(usual(beside(there, never))?.provider).toBe("openai");
      expect(usual(beside(not, no))?.provider).toBe("chatgpt");
      // Without the list only, a model can still be entered by its id.
      const away = beside(there, "chatgpt_unreachable");
      expect(usual(away)?.provider).toBe("chatgpt");
    });

    test("whoever is signed out reads that, and not that a list is missing", () => {
      const { groups } = groupsOf(
        {
          ...listed([], "chatgpt_signed_out"),
          facts: {
            ...NOTHING,
            chatgpt: { is: "away", why: "again", text: "Again.", chosen: true },
          },
        },
        other,
      );
      expect(groups[0]?.closed).toBe("Again.");
      expect(groups[0]?.unlisted).toBeUndefined();
    });
  });

  test("what an agent has is always there, wherever it is from", () => {
    const rows = (facts: Partial<Facts>, chosen: Chosen, proxied?: string[]) =>
      groupsOf(offer(facts, proxied), chosen)
        .groups.find(({ provider }) => provider === chosen.provider)
        ?.first.map(({ name }) => name);
    // Without a key any more.
    expect(rows({ claude_plan: ON_MAX }, at("anthropic", "sonnet-5"))).toEqual([
      "SONNET-5",
    ]);
    // A plan takes one of its company that it doesn't list.
    expect(rows({ claude_plan: ON_MAX }, at("claude_plan", "opus-5"))).toEqual([
      "SONNET",
      "OPUS",
      "OPUS-5",
    ]);
    // One that the user has taken out of their LiteLLM.
    expect(
      rows({ litellm: A_PROXY }, at("litellm", "gone"), ["coder"]),
    ).toEqual(["coder", "gone"]);
  });

  test("before there is any place the companies show what is to come", () => {
    const { groups, isEmpty } = groupsOf(offer({}), at("anthropic", "opus-5"));
    expect(isEmpty).toBe(true);
    expect(groups.map(({ name, first }) => [name, first.length])).toEqual([
      ["Anthropic", 1],
      ["OpenAI", 1],
      ["Fireworks", 1],
    ]);
  });

  test("a model has to be picked or named", () => {
    expect(wrongModel(at("litellm", ""))).toBe("Pick one of the models.");
    expect(wrongModel({ ...other, model: "with space" })).toMatch(/id/);
    expect(wrongModel(at("claude_plan", "opus"))).toBeUndefined();
  });
});
