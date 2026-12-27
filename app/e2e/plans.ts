// The plans that agents can use, for tests of what the app makes of them. No test
// signs in anywhere, and none asks a real coding tool.
//
// The Claude plan is the engine's own answer: it asks the script of claude-tool.ts.
// What nobody can bring about without a real account is put in front of the
// engine's answers, in the main process: a sign-in with ChatGPT, its models, a plan
// that is used up, and replies on a plan.
//
// Behind it the engine works as always. An agent on a plan is one with a key to
// it, the key is one that the tests' provider takes, and the page is told of
// neither. So a message goes all the way, and an answer comes back.

import type {
  ClaudePlanState,
  PlanQuestion,
  SignInState,
} from "@goober/protocol";
import { CHANNEL } from "../src/preload/api.ts";
import type { PlanId } from "../src/renderer/settings/providers.ts";
import { ClaudeTool } from "./claude-tool.ts";
import type { Goober } from "./goober.ts";

type Thing = Record<string, unknown>;
type Answer = { result?: unknown; error?: unknown };
type Handler = (
  event: unknown,
  method: string,
  params?: Record<string, unknown>,
) => Promise<Answer>;

/** Nobody has the tool. */
export const NO_TOOL: ClaudePlanState = {
  // The page goes by the setting.
  enabled: false,
  tool: "missing",
  version: null,
  oldest: "2.1.358",
  sign_in: null,
  plan: null,
  used_up: null,
};
const TOOL = { ...NO_TOOL, tool: "ready", version: "2.1.358" } as const;
export const SIGNED_OUT: ClaudePlanState = { ...TOOL, sign_in: "none" };
export const ON_MAX: ClaudePlanState = {
  ...TOOL,
  sign_in: "plan",
  plan: "max",
};

export const NOBODY: SignInState = {
  phase: "signed_out",
  account: null,
  again: null,
  notice: null,
  signed_out: null,
  error: null,
  provider_code: null,
};

/** What the engine says about a round of an agent on a plan, in place of its own. */
interface Round {
  /** For what it wants to know, whatever that was. */
  question?: { code: string; plan?: Partial<PlanQuestion> };
  /** Why a reply that broke off did so. */
  end?: string;
  /** The reply that is written waits for its turn. */
  waits?: boolean;
}

interface Said {
  /** What a method answers from now on. Undefined goes to the engine. */
  answers: Record<string, unknown>;
  /** Those that don't answer yet. */
  silent: string[];
  /** Plans that this engine has never heard of. */
  unknown: string[];
  /** What the last reply on the Claude plan has found out. */
  used_up: ClaudePlanState["used_up"];
  /** So often the tool is being asked right now. */
  looking: number;
  round: Round;
  /** What the user has chosen, once the engine has something else. */
  dollars: { burst_ask: unknown; daily_stop: unknown } | undefined;
  /** Keys that are only there for the agents on a plan. */
  hidden: string[];
  /** The agents on a plan, by their ids. */
  agents: Record<string, string>;
  /** Somebody else answers with a key, so there are real amounts as well. */
  pays: boolean;
  /** Requests to plans in each session, and all of them on this day. */
  sessions: Record<string, number>;
  used: number;
  /** What the page has asked for, without the answers. */
  asked: [method: string, params: unknown][];
}

/** In front of the engine's own answers. One for each app. */
export class Plans {
  readonly #goober: Goober;

  private constructor(goober: Goober) {
    this.#goober = goober;
  }

  /**
   * The page has nothing of the engine's by then, and loads it once more. It
   * asks about the plan then, and again only when the user comes `back`.
   */
  static async begin(
    goober: Goober,
    claude: ClaudePlanState = NO_TOOL,
  ): Promise<Plans> {
    const channels = [CHANNEL.invoke, CHANNEL.chatgptSignIn, NOBODY] as const;
    await goober.app.evaluate(async ({ ipcMain }, channels) => {
      const [channel, signIn, nobody] = channels;
      // Electron offers no way to put something in front of a handler.
      const { _invokeHandlers: all } = ipcMain as unknown as {
        _invokeHandlers: Map<string, Handler>;
      };
      const real = all.get(channel);
      if (real === undefined) throw new Error("nobody answers the page");
      // No browser opens, and nobody at OpenAI hears of it.
      all.set(signIn, async (event) => {
        const key = "providers.chatgpt.enabled";
        const { result } = await real(event, "settings.get", { keys: [key] });
        // As the engine does it.
        if (!(result as { value: Thing }).value[key])
          return { error: "chatgpt_off" };
        said.answers["chatgpt.sign_in_state"] = { ...nobody, phase: "waiting" };
        return { state: "waiting" } as Answer;
      });
      const BEHIND: Record<string, string> = {
        claude_plan: "anthropic",
        chatgpt: "openai",
      };
      const said: Said = {
        answers: {},
        silent: [],
        unknown: [],
        used_up: null,
        looking: 0,
        round: {},
        dollars: undefined,
        hidden: [],
        agents: {},
        pays: false,
        sessions: {},
        used: 0,
        asked: [],
      };
      Object.assign(globalThis, { said });
      /** Those of the agents on a plan say so, wherever they are. */
      const told = (it: unknown): unknown => {
        if (Array.isArray(it)) return it.map(told);
        if (it === null || typeof it !== "object") return it;
        const thing = Object.fromEntries(
          Object.entries(it).map(([key, value]) => [key, told(value)]),
        ) as Thing;
        const plan = said.agents[`${thing["id"]}`];
        if (plan && "provider" in thing) thing["provider"] = plan;
        const isTheirs = said.agents[`${thing["agent_id"]}`] !== undefined;
        if (isTheirs && thing["cost"])
          thing["cost"] = { micro_usd: null, basis: "plan" };
        const { question, end, waits } = said.round;
        if (isTheirs && question && "reserve_micro_usd" in thing) {
          const nothing = { used: null, limit: null, more: null };
          Object.assign(thing, {
            code: question.code,
            reason: null,
            reserve_micro_usd: null,
            spent_micro_usd: null,
            limit_micro_usd: null,
            plan: question.plan
              ? { ...nothing, resets_at: null, ...question.plan }
              : null,
          });
        }
        if (isTheirs && end && thing["state"] === "interrupted")
          thing["end"] = { code: end, status: null, retry_at: null };
        if (waits && "waits_for_place" in thing)
          thing["waits_for_place"] = Object.keys(said.agents)[0];
        return thing;
      };
      const ready = new Set<string>();
      all.set(channel, async (event, method, params = {}) => {
        said.asked.push([method, params]);
        while (said.silent.includes(method))
          await new Promise((later) => setTimeout(later, 20));
        const given = said.answers[method];
        if (given !== undefined) return { result: given };
        const provider = `${params["provider"]}`;
        const behind = BEHIND[provider];
        const ask = async (more: Thing = {}) => {
          const { result, error } = await real(event, method, {
            ...params,
            ...more,
          });
          return error ? { error } : { result: told(result) as Thing };
        };
        switch (method) {
          case "claude_plan.state": {
            if (said.unknown.includes("claude_plan"))
              return { error: { code: "unknown_method", message: "" } };
            said.looking += 1;
            const { result, error } = await ask();
            said.looking -= 1;
            if (error) return { error };
            return { result: { ...result, used_up: said.used_up } };
          }
          case "limits.get":
            return said.dollars ? { result: said.dollars } : ask();
          case "limits.set":
            if (said.dollars) said.dollars = { ...said.dollars, ...params };
            return ask();
          case "secrets.exists":
            return said.hidden.includes(provider)
              ? { result: { exists: false } }
              : ask();
          case "secrets.set":
            said.hidden = said.hidden.filter((key) => key !== provider);
            return ask();
          case "usage.today":
          case "usage.session": {
            const { result, error } = await ask();
            if (error) return { error };
            const isToday = method === "usage.today";
            const spent = isToday ? "spent_micro_usd" : "cost_micro_usd";
            const requests = isToday
              ? said.used
              : (said.sessions[`${params["id"]}`] ?? 0);
            // Behind it a key pays for those as well.
            const hasPlans = Object.keys(said.agents).length > 0;
            const nothing = hasPlans &&
              !said.pays && {
                [spent]: 0,
                reserved_micro_usd: 0,
                unpriced: 0,
              };
            return {
              result: { ...result, ...nothing, plan_requests: requests },
            };
          }
          case "models.list": {
            // The engine has no list for this one yet.
            if (provider !== "chatgpt" || said.unknown.includes(provider))
              return ask();
            const { result, error } = await ask({ provider: "openai" });
            if (error) return { error };
            const models = result?.["models"] as Thing[];
            return {
              result: { models: models.map((it) => ({ ...it, rates: null })) },
            };
          }
          case "agent.create":
          case "agent.update": {
            const changes = "provider" in params;
            if (behind !== undefined && !ready.has(behind)) {
              ready.add(behind);
              // What the engine wants before it asks anybody. The page still
              // hears what the user has chosen.
              const before = await real(event, "limits.get", {});
              said.dollars = before.result as Said["dollars"];
              const limits = { burst_ask: "off", daily_stop: "off" };
              await real(event, "limits.set", limits);
              const name = { provider: behind };
              const { result } = await real(event, "secrets.exists", name);
              if (!(result as { exists: boolean }).exists) {
                said.hidden.push(behind);
                await real(event, "secrets.set", { ...name, key: "x" });
              }
            }
            type Details = { value: { agent: Thing } };
            const more: Thing =
              behind === undefined ? {} : { provider: behind };
            if (changes && method === "agent.update") {
              // From a company to its plan nothing changes in the engine, and
              // then its answer is no news to the page. So it was somewhere else
              // in between.
              const { id } = params;
              const now = (await real(event, "agent.get", { id })).result;
              more["model"] =
                params["model"] ?? (now as Details).value.agent["model"];
              const elsewhere = { id, provider: "fireworks", model: "any" };
              await real(event, "agent.update", elsewhere);
            }
            const { result, error } = await ask(more);
            if (error) return { error };
            const { value } = result as unknown as Details;
            const id = `${value.agent["id"]}`;
            if (behind !== undefined) said.agents[id] = provider;
            else if (changes) {
              said.pays = true;
              delete said.agents[id];
            }
            return { result: told(result) };
          }
          case "session.send_message":
            if (Object.keys(said.agents).length > 0) {
              const id = `${params["session_id"]}`;
              said.sessions[id] = (said.sessions[id] ?? 0) + 1;
              said.used += 1;
            }
            return ask();
          default:
            return ask();
        }
      });
    }, channels);
    const plans = new Plans(goober);
    await plans.claude(claude);
    await plans.chatgpt({});
    await goober.page.reload();
    return plans;
  }

  async #set(change: Partial<Said>): Promise<void> {
    await this.#goober.app.evaluate((_, { answers, ...change }) => {
      const { said } = globalThis as unknown as { said: Said };
      Object.assign(said, change);
      Object.assign(said.answers, answers);
    }, change);
  }

  #say(method: string, answer: unknown): Promise<void> {
    return this.#set({ answers: { [method]: answer } });
  }

  /** What the engine finds from now on, and not what it is asking for now. */
  async claude(state: ClaudePlanState): Promise<void> {
    await this.#goober.app.evaluate(async () => {
      const { said } = globalThis as unknown as { said: Said };
      while (said.looking > 0)
        await new Promise((later) => setTimeout(later, 20));
    });
    await this.#set({ used_up: state.used_up });
    await new ClaudeTool(this.#goober).is(state);
  }

  /** As with an engine that can't use any. */
  without(...plans: PlanId[]): Promise<void> {
    return this.#set({ unknown: plans });
  }

  chatgpt(state: Partial<SignInState>): Promise<void> {
    return this.#say("chatgpt.sign_in_state", { ...NOBODY, ...state });
  }

  /** What the engine says to this from now on. */
  says(method: string, answer: object): Promise<void> {
    return this.#say(method, answer);
  }

  /** Until the next call, these say nothing. */
  silence(...methods: string[]): Promise<void> {
    return this.#set({ silent: methods });
  }

  /** So many requests have gone to plans today. */
  used(requests: number): Promise<void> {
    return this.#set({ used: requests });
  }

  /** What it says about rounds from now on, wherever the engine has said it. */
  round(round: Round): Promise<void> {
    return this.#set({ round });
  }

  /** What there is now of what the engine doesn't have yet. */
  async kept(): Promise<Pick<Said, "agents" | "asked">> {
    return this.#goober.app.evaluate(() => {
      const { said } = globalThis as unknown as { said: Said };
      const { agents, asked } = said;
      return { agents, asked };
    });
  }

  /** The user has chosen it, and the limits for it. */
  async use(plan: PlanId): Promise<void> {
    if (plan === "claude_plan") await this.claude(ON_MAX);
    else await this.chatgpt({ phase: "signed_in", account: "Sam Rivera" });
    await this.#goober.page.evaluate(
      async ([plan, limits]) => {
        const { goober } = window;
        const set = (method: string, params: object) =>
          goober.invoke(method as "settings.set", params);
        // The one with ChatGPT is on from the beginning.
        if (plan === "claude_plan")
          await set("claude_plan.set_enabled", { enabled: true });
        await set("limits.set_plan", limits);
      },
      [
        plan,
        { burst_ask: { requests: 20 }, daily_stop: { requests: 300 } },
      ] as const,
    );
    await this.#goober.page.reload();
  }

  /** As when the user comes back from another program. */
  async back(): Promise<void> {
    await this.#goober.page.evaluate(() => {
      window.dispatchEvent(new Event("focus"));
    });
  }
}
