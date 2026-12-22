// Agents who joined a session through a provider that had nothing of it. The user
// is told before anybody is asked, so it waits here until they have read it or it
// isn't true any more, whichever screen they are on.

import type { ProviderChanged } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { listen, readAll } from "../../nav/data/workspace.ts";
import type { Line } from "./conversation.ts";

export interface Joined {
  session: string;
  /** Where the user has added the agent, and is told. Without one: the main line. */
  thread?: string | undefined;
  agent: string;
  change: ProviderChanged;
}

/** As much as this has to know of an agent. */
interface Who {
  provider: string;
  archived: boolean;
}

/**
 * What is still true after this. The provider has had all of it as soon as one
 * of its agents is asked, also in a thread.
 */
export function stillTrue(
  all: readonly Joined[],
  message: Delivery,
  find: (agent: string) => Who | undefined,
): readonly Joined[] {
  // Nobody knows what happened meanwhile. The composer says it once more when
  // the agent is about to be asked.
  if (message.push === "resync_required") return [];
  if (message.push !== "event") return all;
  const { kind, data, entity_id } = message;
  const left = all.filter(({ session, agent, change }) => {
    if (kind === "session.purged" && session === entity_id) return false;
    // It is asked through another provider by now, or not at all.
    const now = find(agent);
    return !now || (!now.archived && now.provider === change.provider);
  });
  if (kind !== "turn.started" || typeof data.agent_id !== "string") return left;
  const { agent_id: asked, session_id } = data;
  const provider = find(asked)?.provider;
  return left.flatMap((each) => {
    const { session, agent, change } = each;
    if (session !== session_id) return each;
    if (agent === asked || change.provider === provider) return [];
    if (provider === undefined || change.before.includes(provider)) return each;
    const before = [...change.before, provider];
    return { ...each, change: { ...change, before } };
  });
}

let all: readonly Joined[] = [];
const watchers = new Set<() => void>();

function set(next: readonly Joined[]): void {
  if (next.length === all.length && next.every((each, at) => each === all[at]))
    return;
  all = next;
  for (const watcher of [...watchers]) watcher();
}

const watch = (changed: () => void): (() => void) => {
  watchers.add(changed);
  return () => watchers.delete(changed);
};

listen((message) => {
  if (all.length === 0) return;
  const agents = readAll("agents");
  set(stillTrue(all, message, (id) => agents.get(id)));
});

export const leaveNotice = (joined: Joined): void => set([...all, joined]);

export const wasRead = (joined: Joined): void =>
  set(all.filter((each) => each !== joined));

/** The oldest one of a line. The next one comes once that is read. */
export const useJoined = ({ session, thread }: Line): Joined | undefined =>
  useSyncExternalStore(watch, () =>
    all.find((each) => each.session === session && each.thread === thread),
  );
