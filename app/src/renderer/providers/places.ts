// Where agents can get their models: a plan that the user has, a key, or a proxy
// of their own. This is all that the rest of the app has to know about one: is
// it there, has the user chosen it, and which way leads on. What each of them is
// called and what was found is said in place-words.ts, and place-facts.ts asks.

import type { ClaudePlanState, PlanUsedUp } from "@goober/protocol";
import { type Company, isPlan, LITELLM } from "../settings/providers.ts";

/** In the order that they are shown in. The plans have their ids as providers. */
export const PLACES = ["claude_plan", "chatgpt", "keys", "litellm"] as const;
export type PlaceId = (typeof PLACES)[number];

/** Which of them an agent with this provider is at. */
export const placeOfProvider = (provider: string): PlaceId =>
  isPlan(provider) || provider === LITELLM ? provider : "keys";

/** Whether an agent with this provider could answer, as far as anybody knows. */
export function isWayTo(facts: Facts, provider: string): boolean {
  const place = placeOfProvider(provider);
  const { is, chosen } = facts[place];
  if (is === "looking") return true;
  if (is !== "ready" || !chosen) return false;
  const { keys } = facts;
  return (
    place !== "keys" ||
    (keys.is === "ready" && keys.companies.some((it) => it === provider))
  );
}

/**
 * - `looking`: nobody knows yet.
 * - `ready`: agents can use it, once the user has chosen it.
 * - `away`: something has to be done first. `why` says what.
 */
type Fact<There, Why> = { chosen: boolean } & (
  | { is: "looking" }
  | ({ is: "ready" } & There)
  | ({ is: "away" } & Why)
);

/** `absent` is one that the engine can't use, see offered.ts. It isn't shown. */
type PlanFact<There, Why> = Fact<There, Why> | { is: "absent"; chosen: false };

export interface Facts {
  claude_plan: PlanFact<
    // Used up, it is still there: it has usage again before long.
    Pick<ClaudePlanState, "plan" | "used_up">,
    {
      why:
        | "missing"
        | "too_old"
        | "not_original"
        | "not_safe"
        | "unclear"
        | "signed_out"
        | "pays_with_key"
        | "other_sign_in";
    }
  >;
  chatgpt: PlanFact<
    { account: string | null },
    { why: "signed_out" } | { why: "again"; text: string } | { why: "unclear" }
  >;
  /** Whether there is a key is asked without reading it. */
  keys: Fact<{ companies: readonly Company[] }, { why: "no_key" }>;
  litellm: Fact<
    { address: string; models: number },
    { why: "no_address" } | { why: "no_key" | "no_models"; address: string }
  >;
}

/** `install` is for a tool that is there and can't stay as it is. */
const MAKER_WAYS = ["get", "update", "install"] as const;
export type MakerWay = (typeof MAKER_WAYS)[number];
export const isMakerWay = (way: Way): way is MakerWay =>
  (MAKER_WAYS as readonly Way[]).includes(way);

/** What the one button of a place does. */
export type Way =
  | "use"
  /** The tool's own sign-in, in a terminal. */
  | "sign_in"
  /** The same, for somebody who pays in another way now. */
  | "change_sign_in"
  /** To the pages of whoever makes the tool. */
  | MakerWay
  | "look_again"
  /** In the browser. */
  | "continue"
  | "add_key"
  | "set_up";

export interface Choice {
  id: PlaceId;
  is: "looking" | "ready" | "away";
  chosen: boolean;
  /** Undefined while nobody knows. */
  way: Way | undefined;
}

type ClaudeWhy = Extract<Facts["claude_plan"], { is: "away" }>["why"];

const CLAUDE_WAYS: Record<ClaudeWhy, Way> = {
  missing: "get",
  too_old: "update",
  not_original: "install",
  not_safe: "install",
  unclear: "look_again",
  signed_out: "sign_in",
  pays_with_key: "change_sign_in",
  other_sign_in: "change_sign_in",
};

export function wayOf(facts: Facts, id: PlaceId): Way | undefined {
  const { is } = facts[id];
  if (is === "looking" || is === "absent") return undefined;
  if (is === "ready") return "use";
  switch (id) {
    case "claude_plan": {
      const fact = facts.claude_plan;
      return fact.is === "away" ? CLAUDE_WAYS[fact.why] : undefined;
    }
    case "chatgpt":
      return "continue";
    case "keys":
      return "add_key";
    case "litellm":
      return "set_up";
  }
}

export const choicesOf = (facts: Facts): Choice[] =>
  PLACES.flatMap((id) => {
    const { is, chosen } = facts[id];
    return is === "absent" ? [] : [{ id, is, chosen, way: wayOf(facts, id) }];
  });

/** Those that lead out of the app, or that only ask once more. */
const isElsewhere = (way: Way): boolean =>
  isMakerWay(way) || way === "look_again";

/**
 * The one whose button stands out: the first that is ready, or else the first
 * that can be finished in the app. Undefined while one that comes before it
 * isn't known yet, so that it doesn't move away from under the pointer.
 */
export function mainOf(choices: readonly Choice[]): PlaceId | undefined {
  const first = choices.find(({ is }) => is !== "away");
  if (first !== undefined) return first.is === "ready" ? first.id : undefined;
  return choices.find(({ way }) => way && !isElsewhere(way))?.id;
}

/** Until the time that came with it, or until somebody hears otherwise. */
export const isUsedUp = ({ resets_at: at }: PlanUsedUp): boolean =>
  at === null || at > Date.now();

/**
 * Those that agents can use: chosen, and there. One that is still looked for
 * was there when the user chose it, and most likely still is.
 */
export const inUse = (facts: Facts): PlaceId[] =>
  PLACES.filter((id) => facts[id].chosen && facts[id].is !== "away");

/**
 * Whether it is known by now what the user has. The engine says that at once. A
 * plan that a program has to be asked about counts by whether it is chosen.
 */
export const isSettled = ({ keys, chatgpt }: Facts): boolean =>
  keys.is !== "looking" && chatgpt.is !== "looking";

/** What the engine says about the tool, as a fact. */
export function claudeFact(
  state: ClaudePlanState | "failed" | "absent" | undefined,
  chosen: boolean,
): Facts["claude_plan"] {
  if (state === undefined) return { is: "looking", chosen };
  if (state === "absent") return { is: "absent", chosen: false };
  const away = (why: ClaudeWhy) => ({ is: "away", why, chosen }) as const;
  if (state === "failed") return away("unclear");
  switch (state.tool) {
    case "missing":
    case "too_old":
    case "not_original":
    case "not_safe":
      return away(state.tool);
    case "silent":
      return away("unclear");
    case "ready":
      break;
  }
  const { plan, used_up } = state;
  switch (state.sign_in) {
    case "plan":
      return { is: "ready", plan, used_up, chosen };
    case "none":
      return away("signed_out");
    case "key":
      return away("pays_with_key");
    case "other":
      return away("other_sign_in");
    default:
      return away("unclear");
  }
}
