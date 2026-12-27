// What terminals are called that the user has not named. A coding tool is called
// what it says that it works on, or else by its own name. "Terminal 3" has the
// smallest number that was free in its project, or in the home folder, when it
// was started. The engine gives it once. So every window says the same, and that
// name never changes by itself.

import type { StoredText } from "@goober/protocol";
import { marked } from "../../identifiers/names.tsx";
import type { TabFacts } from "./kinds.ts";

/** What the user calls it. Undefined when they don't, or it was deleted. */
export const ownName = (
  name: StoredText | null | undefined,
): string | undefined =>
  name && name !== "purged" ? marked(name.text) : undefined;

/** Characters of a title in a name. All of it is in the tooltip. */
const TITLE = 60;

/**
 * The name of a coding tool, by what it says that it works on. Undefined when it
 * says nothing, or only what it is called.
 */
export function givenName(
  title: string | null | undefined,
  tool: string,
): Pick<TabFacts, "name" | "given"> | undefined {
  const all = marked(title ?? "").trim();
  if (all === "" || all.toLowerCase() === tool.toLowerCase()) return undefined;
  const letters = [...all];
  const name =
    letters.length > TITLE
      ? `${letters
          .slice(0, TITLE - 1)
          .join("")
          .trimEnd()}\u2026`
      : all;
  return { name, given: { by: tool, all } };
}

/** The number says the most, so it is the end that is never cut. */
export const defaultName = (
  number: number | null | undefined,
): { name: string; tail?: string } =>
  typeof number === "number"
    ? { name: "Terminal", tail: ` ${number}` }
    : { name: "Terminal" };
