// The handle of an agent: what the app can say about one by itself, and one to
// begin with, made from the name. The rules are the engine's (`names.rs` in
// goober-chat), and it has the last word.

import { plainName, written } from "../identifiers/names.tsx";
import { explainCode, hasCode, Refusal } from "../nav/data/problems.ts";
import type { AgentEntry } from "../nav/data/workspace.ts";
import { folderName } from "../workspaces/slug.ts";

const HANDLE = /^[a-z][a-z0-9_-]{1,31}$/;
const LONGEST = 32;

/** The app speaks under it itself. */
const RESERVED = "goober";

/** For a name that has no letter a handle can have. */
const NONE = "agent";

/** The code of what is wrong with it. Who has it already is another question. */
export function wrongHandle(handle: string): string | undefined {
  if (!HANDLE.test(handle)) return "handle_invalid";
  return handle === RESERVED ? "handle_reserved" : undefined;
}

/**
 * "Margo" is `margo`, and the second one `margo2`. `taken` has them in lower
 * case. Without a name there is no handle either.
 */
export function suggestHandle(
  name: string,
  taken: ReadonlySet<string>,
): string {
  if (name.trim() === "") return "";
  const start = (folderName(name) ?? "")
    .replace(/^[^a-z]+/, "")
    .slice(0, LONGEST)
    .replace(/[-_]+$/, "");
  const base = start.length < 2 ? NONE : start;
  for (let number = 1; ; number++) {
    const end = number === 1 ? "" : String(number);
    const handle = base.slice(0, LONGEST - end.length) + end;
    if (wrongHandle(handle) === undefined && !taken.has(handle)) return handle;
  }
}

type Agents = ReadonlyMap<string, AgentEntry>;

const handleOf = (agent: AgentEntry) => written(agent.handle).toLowerCase();

export const handlesOf = (agents: Agents): ReadonlySet<string> =>
  new Set([...agents.values()].map(handleOf));

/** Who has it. Archived agents keep theirs, so it can be a surprise. */
export function takenBy(agents: Agents, handle: string): string | undefined {
  const owner = [...agents.values()].find(
    (agent) => handleOf(agent) === handle.toLowerCase(),
  );
  if (owner === undefined) return undefined;
  const who = plainName(owner.name);
  return owner.archived
    ? `${who} is archived and keeps @${handle}, so that old conversations stay clear. Pick another.`
    : `${who} already uses @${handle}. Pick another.`;
}

/** What is wrong with it, as far as the app can tell. */
export function sayHandle(agents: Agents, handle: string): string | undefined {
  const code = wrongHandle(handle);
  return code === undefined ? takenBy(agents, handle) : explainCode(code);
}

/** Says who has it when the engine only says that somebody does. */
export async function unlessTaken<T>(
  agents: Agents,
  handle: string,
  job: () => Promise<T>,
): Promise<T> {
  try {
    return await job();
  } catch (error) {
    const said = hasCode(error, "handle_taken") && takenBy(agents, handle);
    if (!said) throw error;
    throw new Refusal(said, "handle");
  }
}
