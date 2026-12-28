// What git says to the name of a branch, before anybody asks it: one sentence for
// each reason, so that it can stand at the field while a name is typed. The
// engine has the same rules (`check_branch_name` in goober-worktree) and the last
// word.

import { parts } from "../shell/hidden.ts";

export const LOCAL = "refs/heads/";
export const FETCHED = "refs/remotes/";

/** The most bytes in the name of one. */
const LONGEST = 240;

/** What a pattern or an expression of git's is made of. */
const NEVER = /[~^:?*[\\]/;

/**
 * Whether somebody is probably still typing: nothing is wrong with it once
 * something more has come.
 */
export const isUnfinished = (name: string): boolean =>
  name === "" || /[/.]$/.test(name);

/** Why git takes no branch with this name. Undefined when it does. */
export function whyNotBranch(name: string): string | undefined {
  if (name === "") return "Give the branch a name.";
  if (parts(name, "").some((part) => typeof part !== "string"))
    return "There is a character in this name that nobody can see. Type it again.";
  if (name.startsWith("-")) return "A branch can't start with a dash.";
  if (/\s/.test(name)) return "A branch can't have spaces. Use a dash instead.";
  const never = NEVER.exec(name)?.[0];
  if (never !== undefined) return `A branch can't have ${never} in its name.`;
  if (name.startsWith("/")) return "A branch can't start with a slash.";
  if (name.endsWith("/")) return "A branch can't end with a slash.";
  if (name.includes("//")) return "A branch can't have two slashes in a row.";
  if (name.includes("..")) return "A branch can't have two dots in a row.";
  if (name.endsWith(".")) return "A branch can't end with a dot.";
  if (/(^|\/)\./.test(name))
    return "A branch can't start with a dot, and neither can what follows a slash.";
  if (/\.lock(\/|$)/.test(name))
    return "Git keeps names that end with .lock for itself.";
  if (name.includes("@{")) return "A branch can't have @{ in its name.";
  if (name === "@" || name === "HEAD")
    return `Git keeps the name ${name} for itself.`;
  if (name.startsWith("refs/"))
    return "Leave out refs/heads/ and start with the name itself.";
  if (new TextEncoder().encode(name).length > LONGEST)
    return "This name is too long for a branch.";
  return undefined;
}

/**
 * Why there can't be another one with this name in a repository. `names` are the
 * full names of what is there. Git keeps branches as files, so one can't be the
 * folder of another, and most Macs don't tell capitals apart.
 */
export function inTheWay(
  name: string,
  names: readonly string[],
): { exists: boolean; says: string } | undefined {
  const wanted = name.toLowerCase();
  for (const full of names) {
    if (!full.startsWith(LOCAL)) continue;
    const there = full.slice(LOCAL.length);
    const small = there.toLowerCase();
    if (there === name)
      return { exists: true, says: `There is a branch ${name} already.` };
    if (small === wanted)
      return {
        exists: false,
        says: `There is a branch ${there} already, and only capitals are different.`,
      };
    if (wanted.startsWith(`${small}/`))
      return {
        exists: false,
        says: `There is a branch called ${there}, so git can't have one that starts with ${there}/.`,
      };
    if (small.startsWith(`${wanted}/`))
      return {
        exists: false,
        says: `There are branches that start with ${there.slice(0, name.length)}/, so git can't have one called ${name}.`,
      };
  }
  return undefined;
}

/** What comes before the last part, such as `feature/`. Can be empty. */
export const prefixOf = (branch: string): string =>
  branch.slice(0, branch.lastIndexOf("/") + 1);

/** The name without `refs/heads/`, or what a branch of a remote is called here. */
export function localName(full: string, remotes: readonly string[]): string {
  if (full.startsWith(LOCAL)) return full.slice(LOCAL.length);
  const rest = full.slice(FETCHED.length);
  // The name of a remote can have a slash in it.
  const remote = [...remotes]
    .sort((a, b) => b.length - a.length)
    .find((each) => rest.startsWith(`${each}/`));
  return rest.slice((remote?.length ?? rest.indexOf("/")) + 1);
}

/** What can be opened: all that are here, and the fetched ones that are not. */
export function openable(
  names: readonly string[],
  remotes: readonly string[],
): string[] {
  const seen = names.filter((name) =>
    parts(name, "").every((part) => typeof part === "string"),
  );
  const here = new Set(seen.filter((name) => name.startsWith(LOCAL)));
  const fetched = seen.filter(
    (name) =>
      name.startsWith(FETCHED) &&
      !here.has(`${LOCAL}${localName(name, remotes)}`),
  );
  return [...here, ...fetched];
}

/**
 * Which one is meant by what somebody typed or pasted. When two remotes have it,
 * the one of the first: the engine puts the one first that is followed here.
 */
export function branchMeant(
  typed: string,
  names: readonly string[],
  remotes: readonly string[],
): string | undefined {
  const name = typed.trim();
  if (name === "") return undefined;
  const has = (full: string) => (names.includes(full) ? full : undefined);
  return (
    has(name) ??
    has(LOCAL + name) ??
    // Whoever picks the one of a remote means the one here that follows it.
    fetched(name, names, remotes)
  );
}

function fetched(
  name: string,
  names: readonly string[],
  remotes: readonly string[],
): string | undefined {
  const all = [
    // In full, it can only be this one.
    FETCHED + name,
    ...remotes.map((remote) => `${FETCHED}${remote}/${name}`),
  ];
  const found =
    all.find((full) => names.includes(full)) ??
    // Of a remote that is not in the settings any more.
    names.find(
      (full) => full.startsWith(FETCHED) && localName(full, remotes) === name,
    );
  if (found === undefined) return undefined;
  const here = LOCAL + localName(found, remotes);
  return names.includes(here) ? here : found;
}
