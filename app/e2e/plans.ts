// The plans that agents can use, for tests of what the app makes of them. No test
// signs in anywhere, and none asks a real coding tool.
//
// Everything about the Claude plan is the engine's own: it asks the script of
// claude-tool.ts, which also writes the replies. What nobody can bring about without
// a real account is put in front of the engine's answers, in the main process: a
// sign-in with ChatGPT and the models that come with it. An agent on that plan is
// one with a key to the engine. The page is told otherwise, and it can't answer.

import type { ClaudePlanState, SignInState } from "@goober/protocol";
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

interface Said {
  /** What a method answers from now on. Undefined goes to the engine. */
  answers: Record<string, unknown>;
  /** Plans that this engine has never heard of. */
  unknown: string[];
  /** Who is signed in with ChatGPT once the user has changed their mind. */
  cancelled: SignInState | undefined;
  /** Why there is no list of ChatGPT's models for somebody who is signed in. */
  missing: string | undefined;
  /** How often the page has wanted that list from OpenAI. */
  wanted: number;
  /** It came. */
  isListed: boolean;
  /** So often the tool is being asked right now. */
  looking: number;
  /** The agents with ChatGPT, by their ids. */
  agents: string[];
  /** What the page has asked for, without the answers. */
  asked: string[];
}

/** In front of the engine's own answers. One for each app. */
export class Plans {
  readonly #goober: Goober;
  readonly tool: ClaudeTool;

  private constructor(goober: Goober) {
    this.#goober = goober;
    this.tool = new ClaudeTool(goober);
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
      const said: Said = {
        answers: {},
        unknown: [],
        cancelled: undefined,
        missing: undefined,
        wanted: 0,
        isListed: false,
        looking: 0,
        agents: [],
        asked: [],
      };
      Object.assign(globalThis, { said });
      /** The agents with ChatGPT say so, wherever they are. */
      const told = (it: unknown): unknown => {
        if (Array.isArray(it)) return it.map(told);
        if (it === null || typeof it !== "object") return it;
        const thing = Object.fromEntries(
          Object.entries(it).map(([key, value]) => [key, told(value)]),
        ) as Thing;
        if (said.agents.includes(`${thing["id"]}`) && "provider" in thing)
          thing["provider"] = "chatgpt";
        return thing;
      };
      const unknown = { error: { code: "unknown_method", message: "" } };
      all.set(channel, async (event, method, params = {}) => {
        said.asked.push(method);
        const given = said.answers[method];
        if (given !== undefined) return { result: given };
        const isChatGpt = params["provider"] === "chatgpt";
        const ask = async (more: Thing = {}) => {
          const { result, error } = await real(event, method, {
            ...params,
            ...more,
          });
          return error ? { error } : { result: told(result) as Thing };
        };
        switch (method) {
          case "claude_plan.state": {
            if (said.unknown.includes("claude_plan")) return unknown;
            said.looking += 1;
            const answer = await ask();
            said.looking -= 1;
            return answer;
          }
          case "chatgpt.sign_in_cancel":
            if (said.cancelled === undefined) return ask();
            said.answers["chatgpt.sign_in_state"] = said.cancelled;
            return { result: { cancelled: true } };
          case "models.list": {
            if (!isChatGpt) return ask();
            if (said.unknown.includes("chatgpt"))
              return { error: { code: "provider_unknown", message: "" } };
            // The list comes with a sign-in, and nobody is asked before the limits.
            const missing = async () => {
              const signIn = said.answers["chatgpt.sign_in_state"] as Thing;
              if (signIn["phase"] !== "signed_in") return "chatgpt_signed_out";
              const { result } = await real(event, "limits.get_plan", {});
              const { burst_ask, daily_stop } = result as Thing;
              if (burst_ask === null || daily_stop === null)
                return "plan_limits_not_set";
              return said.missing;
            };
            const why = await missing();
            // OpenAI is asked only when the user wants the list. The engine has it
            // from then on.
            const isAsked = params["ask"] === true;
            if (isAsked) said.wanted += 1;
            if (isAsked || why !== undefined) said.isListed = why === undefined;
            if (!said.isListed)
              return {
                result: { models: [], missing: why ?? "chatgpt_not_asked" },
              };
            const { result, error } = await real(event, method, {
              provider: "openai",
            });
            if (error) return { error };
            const { models } = result as { models: Thing[] };
            return {
              result: {
                // OpenAI says of none that it is the usual one.
                models: models.map((it) => ({
                  ...it,
                  rates: null,
                  usual: false,
                })),
              },
            };
          }
          case "agent.create": {
            if (!isChatGpt) return ask();
            const { result, error } = await ask({ provider: "openai" });
            if (error) return { error };
            const { value } = result as { value: { agent: Thing } };
            said.agents.push(`${value.agent["id"]}`);
            return { result: told(result) };
          }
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

  /** What the engine says to this from now on. */
  says(method: string, answer: object): Promise<void> {
    return this.#set({ answers: { [method]: answer } });
  }

  /** What the engine finds from now on, and not what it is asking for now. */
  async claude(state: ClaudePlanState): Promise<void> {
    await this.#goober.app.evaluate(async () => {
      const { said } = globalThis as unknown as { said: Said };
      while (said.looking > 0)
        await new Promise((later) => setTimeout(later, 20));
    });
    await this.tool.is(state);
  }

  /** As with an engine that can't use any. */
  without(...plans: PlanId[]): Promise<void> {
    return this.#set({ unknown: plans });
  }

  chatgpt(state: Partial<SignInState>): Promise<void> {
    return this.says("chatgpt.sign_in_state", { ...NOBODY, ...state });
  }

  /** What is so as soon as the user presses Cancel, and not before. */
  onCancel(state: Partial<SignInState>): Promise<void> {
    return this.#set({ cancelled: { ...NOBODY, ...state } });
  }

  /** From now on, or not any more. */
  withoutList(missing: string | undefined): Promise<void> {
    return this.#set({ missing });
  }

  /** The names of the methods that the page has called so far. */
  asked(): Promise<string[]> {
    return this.#goober.app.evaluate(() => {
      const { said } = globalThis as unknown as { said: Said };
      return said.asked;
    });
  }

  /** How often the page has called this. */
  async times(method: string): Promise<number> {
    return (await this.asked()).filter((it) => it === method).length;
  }

  /** How often OpenAI would have been asked for its models. */
  wanted(): Promise<number> {
    return this.#goober.app.evaluate(() => {
      const { said } = globalThis as unknown as { said: Said };
      return said.wanted;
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
