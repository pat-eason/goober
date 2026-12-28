// Asks the engine what is there before an agent has answered for the first time.

import { useCallback } from "react";
import { offeredProjects, usualProject } from "../home/choices.ts";
import { useAnswer } from "../nav/data/answer.ts";
import { newestFirst } from "../nav/data/arrange.ts";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { useFacts } from "../providers/place-facts.ts";
import { type Facts, inUse, isSettled } from "../providers/places.ts";
import { call } from "../shell/engine.ts";
import { type Step, stepsOf, type There } from "./steps.ts";

/** So many of the newest sessions are asked for an answer. */
const SOME = 5;

/** Not what was counted: a plan doesn't have to say how much it has written. */
async function hasAnswer(sessions: readonly string[]): Promise<boolean> {
  for (const session_id of sessions) {
    const { messages } = await call("message.list", { session_id });
    if (
      messages.some(
        ({ author, state }) => author === "agent" && state === "complete",
      )
    )
      return true;
  }
  return false;
}

export type Setup =
  | { state: "asking" }
  /** An agent has answered, so there is nothing to set up any more. */
  | { state: "over" }
  | { state: "open"; steps: readonly Step[]; there: There; facts: Facts };

export function useSetup(): Setup {
  const limits = useLimits();
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const [agents, sessions] = [useAll("agents"), useAll("sessions")];
  const facts = useFacts({ look: false });
  const newest = newestFirst(sessions.values()).slice(0, SOME);
  const wanted = newest.map(({ id }) => id).join(" ");
  const ask = useCallback(
    () => hasAnswer(wanted.split(" ").filter((id) => id !== "")),
    [wanted],
  );
  const { answer } = useAnswer(ask);

  if (answer.state === "failed") return { state: "over" };
  if (answer.state === "answered" && answer.value) return { state: "over" };
  // Whether there is a key takes a moment to find out as well.
  if (answer.state === "asking" || !isSettled(facts))
    // Most people who said something got an answer, and theirs is not to jump.
    return { state: newest.length > 0 ? "over" : "asking" };
  const there: There = {
    limits,
    project: usualProject(
      offeredProjects(projects, channels, undefined),
      sessions,
    )?.id,
    places: inUse(facts),
    agents: [...agents.values()].flatMap(({ id, archived }) =>
      archived ? [] : [id],
    ),
  };
  return { state: "open", steps: stepsOf(there), there, facts };
}
