// What terminals are called that the user has not named: "Terminal 3" has the
// smallest number that was free in its project, or in the home folder, when it
// was started. The engine gives it once. So every window says the same, and a
// name never changes by itself.

import type { StoredText } from "@goober/protocol";
import { marked } from "../../identifiers/names.tsx";

/** What the user calls it. Undefined when they don't, or it was deleted. */
export const ownName = (
  name: StoredText | null | undefined,
): string | undefined =>
  name && name !== "purged" ? marked(name.text) : undefined;

/** The number says the most, so it is the end that is never cut. */
export const defaultName = (
  number: number | null | undefined,
): { name: string; tail?: string } =>
  typeof number === "number"
    ? { name: "Terminal", tail: ` ${number}` }
    : { name: "Terminal" };
