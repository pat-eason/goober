// Asks the engine what is there. Whether there is a key is asked without reading
// it, and only until an agent has answered for the first time.

import { useCallback, useEffect } from "react";
import { offeredProjects, usualProject } from "../home/choices.ts";
import { useAnswer } from "../nav/data/answer.ts";
import { newestFirst } from "../nav/data/arrange.ts";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { useModels } from "../providers/data.ts";
import {
  companyOptions,
  LITELLM,
  type Provider,
} from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { type Step, stepsOf, type There } from "./steps.ts";

/** So many of the newest sessions are asked for an answer. */
const SOME = 5;

/** A question with something said back counts what was written. */
async function hasAnswer(sessions: readonly string[]): Promise<boolean> {
  for (const id of sessions)
    if ((await call("usage.session", { id })).output_tokens > 0) return true;
  return false;
}

async function hasKey(provider: string): Promise<boolean> {
  try {
    return (await call("secrets.exists", { provider })).exists;
  } catch {
    // The Keychain is locked. The page of the keys says so.
    return false;
  }
}

async function hasProxy(): Promise<boolean> {
  try {
    const { place, key } = await call("litellm.get", {});
    return place !== null && key !== "missing";
  } catch {
    return false;
  }
}

/** Whom an agent could ask, whether or not there is a model to ask for. */
async function reachable(): Promise<Provider[]> {
  const [proxy, ...keys] = await Promise.all([
    hasProxy(),
    ...companyOptions.map(([provider]) => hasKey(provider)),
  ]);
  const companies = companyOptions.flatMap(([provider], at) =>
    keys[at] ? [provider] : [],
  );
  return proxy ? [...companies, LITELLM] : companies;
}

export type Setup =
  | { state: "asking" }
  /** An agent has answered, so there is nothing to set up any more. */
  | { state: "over" }
  | { state: "open"; steps: readonly Step[]; there: There };

export function useSetup(): Setup {
  const limits = useLimits();
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const [agents, sessions] = [useAll("agents"), useAll("sessions")];
  const models = useModels();
  const newest = newestFirst(sessions.values()).slice(0, SOME);
  const wanted = newest.map(({ id }) => id).join(" ");
  const ask = useCallback(async () => {
    const ids = wanted.split(" ").filter((id) => id !== "");
    if (await hasAnswer(ids)) return undefined;
    return await reachable();
  }, [wanted]);
  const { answer, again } = useAnswer(ask);
  useEffect(() => {
    // Nobody tells when a key comes or goes in the Keychain.
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [again]);

  if (answer.state === "failed") return { state: "over" };
  if (answer.state === "asking")
    // Most people who said something got an answer, and theirs is not to jump.
    return { state: newest.length > 0 ? "over" : "asking" };
  if (answer.value === undefined) return { state: "over" };
  const there: There = {
    limits,
    project: usualProject(
      offeredProjects(projects, channels, undefined),
      sessions,
    )?.id,
    providers: answer.value.filter(
      (provider) => provider !== LITELLM || models.length > 0,
    ),
    agents: [...agents.values()].flatMap(({ id, archived }) =>
      archived ? [] : [id],
    ),
  };
  return { state: "open", steps: stepsOf(there), there };
}
