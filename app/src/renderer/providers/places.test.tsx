import type { SignInState } from "@goober/protocol";
import { describe, expect, test, vi } from "vitest";
import type { ClaudePlanState } from "./claude-plan.ts";
import type { KnownModels } from "./model-names.ts";
import type { Chosen, Offer } from "./offer.ts";
import type { Facts } from "./places.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { choicesOf, claudeFact, inUse, mainOf, placeOfProvider } = await import(
  "./places.ts"
);
const words = await import("./place-words.ts");
const { chatGptFact } = await import("./place-facts.ts");
const { groupsOf, wrongModel } = await import("./offer.ts");
const { noteChosen, usualOf } = await import("./first-place.ts");

const NOTHING: Facts = {
  claude_plan: { is: "away", why: "missing", chosen: false },
  chatgpt: { is: "away", why: "signed_out", chosen: false },
  keys: { is: "away", why: "no_key", chosen: false },
  litellm: { is: "away", why: "no_address", chosen: false },
};
const ON_MAX = { is: "ready", plan: "max", chosen: true } as const;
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
    tool: "ready",
    version: "2.1.320",
    oldest: null,
    sign_in: "plan",
    plan: "team",
  };
  const fact = (change: Partial<ClaudePlanState>) =>
    claudeFact({ ...said, ...change }, false);
  const why = (change: Partial<ClaudePlanState>) => {
    const it = fact(change);
    return it.is === "away" ? it.why : it.is;
  };

  test("only a sign-in with a plan is one", () => {
    expect(fact({})).toEqual({ is: "ready", plan: "team", chosen: false });
    expect(why({ sign_in: "none" })).toBe("signed_out");
    expect(why({ sign_in: "key" })).toBe("pays_with_key");
    expect(why({ sign_in: "other" })).toBe("other_sign_in");
    expect(why({ sign_in: "unknown" })).toBe("unclear");
    expect(why({ sign_in: null })).toBe("unclear");
  });

  test("a tool that can't be asked says which way out there is", () => {
    for (const tool of ["missing", "too_old", "refused"] as const)
      expect(why({ tool, sign_in: null })).toBe(tool);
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
      words.USAGE_CREDITS,
      words.STORES,
      words.CANT_READ("Margo"),
    ].join("\n");
    expect(text).not.toMatch(
      /\bfree\b|no extra|provider|OAuth|\bCLI\b|headless|quota|allow|support|permit|Sign in with Claude/i,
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
      expect(said(plan)).toBe(
        "Claude Code is signed in with your Claude plan.",
      );
  });

  test("a plan in trouble says which, and one in use says nothing", () => {
    const { planTrouble } = words;
    expect(planTrouble(NOTHING, "claude_plan")?.code).toBe("plan_off");
    const facts: Facts = {
      ...NOTHING,
      claude_plan: { is: "away", why: "signed_out", chosen: true },
    };
    expect(planTrouble(facts, "claude_plan")).toEqual({
      code: "plan_away",
      text: "Claude Code isn't signed in.",
    });
    expect(planTrouble(facts, "chatgpt")?.text).toBe(
      "Goober isn't signed in there.",
    );
    const off = { is: "ready", account: null, chosen: false } as const;
    expect(planTrouble({ ...facts, chatgpt: off }, "chatgpt")?.code).toBe(
      "plan_off",
    );
    const looking = { is: "looking", chosen: false } as const;
    expect(
      planTrouble({ ...facts, chatgpt: looking }, "chatgpt"),
    ).toBeUndefined();
    expect(
      planTrouble({ ...NOTHING, claude_plan: ON_MAX }, "claude_plan"),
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
      chatGptFact({ ...state, ...change }, isOn);
    expect(fact({})).toMatchObject({ is: "ready", chosen: true });
    expect(fact({}, false)).toMatchObject({ is: "ready", chosen: false });
    // The setting is on from the beginning, and that is nobody's choice.
    expect(fact({ phase: "signed_out", account: null }).chosen).toBe(false);
    expect(fact({ phase: "waiting", account: null }).chosen).toBe(false);
    expect(chatGptFact(undefined, true)).toEqual({
      is: "looking",
      chosen: false,
    });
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
