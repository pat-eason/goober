import type { Agent } from "@goober/protocol";
import { plainName } from "../identifiers/names.tsx";

/** "Margo uses this", with the names of at most three. */
export function users(agents: readonly Pick<Agent, "name">[]): string {
  if (agents.length === 0) return "No agent uses this yet";
  const names = agents.slice(0, 3).map(({ name }) => plainName(name));
  if (agents.length > 3) names.push(`${agents.length - 3} more`);
  const list = new Intl.ListFormat("en").format(names);
  return `${list} ${agents.length === 1 ? "uses" : "use"} this`;
}
