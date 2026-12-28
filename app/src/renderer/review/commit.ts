// What a coding tool is asked to do with changes that are ready: commit them, push
// them, and open a pull request. Goober's own git does none of that, because it runs
// without the hooks of the repository, and a team relies on those. The user reads the
// text first and can change it, and it is sent like comments are.

import type { ProjectFolder, WorkItem } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { unhidden } from "../shell/hidden.ts";

/** The branch that the changes are on, as far as Goober knows. */
export interface OnBranch {
  name: string;
  /** The branch that it began from. Undefined when that isn't known, or is none. */
  base: string | undefined;
  /** The number of its open pull request. */
  open: number | undefined;
  /** Goober made the folder, so the branch is for this work and for nothing else. */
  isOwn: boolean;
}

/** "main", for a branch here or at a remote. Tags and commits take no pull request. */
function baseOf(ref: string): string | undefined {
  const [, branch] = /^refs\/(?:heads|remotes\/[^/]+)\/(.+)$/s.exec(ref) ?? [];
  return branch;
}

/**
 * Null when what is checked out is no branch, and undefined when nobody knows yet.
 * `item` is about the project's own folder, and says what is checked out there now.
 */
export function branchOf(
  folder: Pick<ProjectFolder, "kind" | "branch" | "base" | "repository_id">,
  item: About,
): OnBranch | null | undefined {
  const isOwn = folder.repository_id !== null;
  const made = written(folder.branch) || undefined;
  const about = folder.kind === "project" ? item : undefined;
  const changes = about?.changes.state === "read" ? about.changes : undefined;
  if (changes?.branch === null) return null;
  const name = changes?.branch ?? made;
  if (name === undefined) return undefined;
  const base = name === made ? baseOf(written(folder.base)) : undefined;
  const pull = about?.pull_request?.pull_request;
  return {
    name,
    base: base === name ? undefined : base,
    open: pull?.state === "open" ? pull.number : undefined,
    isOwn,
  };
}

type About = Pick<WorkItem, "changes" | "pull_request"> | undefined;

/** Something has changed since the branch began, committed or not. */
export const hasWork = (item: About): boolean =>
  item?.changes.state === "read" && item.changes.files > 0;

/** All of it is in its pull request, so there is nothing to ask for. */
export function isAllThere(item: About): boolean {
  if (item?.changes.state !== "read" || item.changes.uncommitted > 0)
    return false;
  const read = item.pull_request;
  const state = read?.pull_request?.state;
  return (
    (state === "open" || state === "merged") &&
    read?.freshness.commit === "same"
  );
}

/** On its button, and above the text. */
export const commitLabel = ({ open }: OnBranch): string =>
  open === undefined ? "Commit and open a pull request" : "Commit and push";

/** Below the button. Nobody should think that the click commits. */
export const whoCommits = (who: string): string =>
  `${who.charAt(0).toUpperCase()}${who.slice(1)} does it. You see the text first.`;

export const NO_BRANCH =
  "The folder isn't on a branch, so there is nothing to push.";

/** On one line, and with nothing in it that can't be seen. */
const named = (name: string): string => `\`${unhidden(name, "")}\``;

/** The names of the two branches and the number are all that is not fixed in it. */
export function commitText({ name, base, open, isOwn }: OnBranch): string {
  const isNew = open === undefined;
  const lines = [
    "Look at all of the changes first, and at how earlier commits and pull requests here are written. Follow that.",
    "Run the checks that this repository asks for, and let its hooks run. Don't skip any. If one fails that has nothing to do with these changes, stop and tell me.",
    "Leave out files that don't belong to this change, and tell me which ones.",
    ...(isOwn
      ? []
      : [
          `The branch is ${named(name)}. If others work from it as well, make a new one for this first.`,
        ]),
    isNew
      ? `Push ${isOwn ? `the branch ${named(name)}` : "the branch"}, and open the pull request${base === undefined ? "" : ` against ${named(base)}`}. If there is one already, pushing is enough.`
      : `Push the branch ${named(name)}. If the description of the pull request isn't right any more, tell me what to change.`,
    "Tell me the address of the pull request at the end.",
  ];
  return [
    isNew
      ? "Commit the changes in this folder and open a pull request."
      : `Commit the changes in this folder and push them to pull request #${open}.`,
    "",
    ...lines.map((line) => `- ${line}`),
  ].join("\n");
}
