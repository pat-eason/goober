// The open decisions in the plan of a session. A coding tool is told of each that
// it is not to choose, so the user should know which there are. They keep nothing
// from starting.

import type { Decision } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { Asked } from "../../nav/data/asked.ts";
import { call } from "../../shell/engine.ts";

/** Many events come with one message. */
const TOGETHER_MS = 30;

const CHANGES = /^(decision|thread)\.|^(message|session)\.purged$/;

const lists = new Map<string, Asked<readonly Decision[]>>();

function listOf(project: string, session: string): Asked<readonly Decision[]> {
  let list = lists.get(session);
  if (list === undefined) {
    const params = { project_id: project, scope: { session } };
    list = new Asked(
      async () => {
        const { value } = await call("decisions.list", params);
        // A build is told nothing of what a thread took along that was let go.
        return value.open.filter(({ set_aside }) => !set_aside);
      },
      (message) => message.push === "event" && CHANGES.test(message.kind),
      TOGETHER_MS,
    );
    lists.set(session, list);
  }
  return list;
}

/** Undefined until they are known. */
export function useOpenDecisions(
  project: string,
  session: string,
): readonly Decision[] | undefined {
  const { watch, now } = listOf(project, session);
  return useSyncExternalStore(watch, now);
}
