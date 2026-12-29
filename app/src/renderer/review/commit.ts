// What a coding tool is asked to do with changes that are ready: commit them, push
// them, and open a pull request. Goober's own git does none of that, because it runs
// without the hooks of the repository, and a team relies on those. The user reads the
// text first and can change it, and it is sent like comments are.

import type { ProjectFolder, WorkItem } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { nameOf, unhidden } from "../shell/hidden.ts";

/** The branch that the changes are on, as far as Goober knows. */
export interface OnBranch {
  name: string;
  /** The branch that it began from. Undefined when that isn't known, or is none. */
  base: string | undefined;
  /** The number of its open pull request. */
  open: number | undefined;
  /** Goober made the folder, so the branch is for this work and for nothing else. */
  isOwn: boolean;
  /**
   * It was there before the folder, as when a colleague began it. Then it can have a
   * pull request that Goober hasn't heard of.
   */
  wasThere: boolean;
  /**
   * Somebody has looked what is checked out. Otherwise it is the branch that Goober
   * made, and there can be another one in the folder by now.
   */
  isSeen: boolean;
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
    wasThere: isOwn && base === name,
    isSeen: changes !== undefined,
  };
}

type About = Pick<WorkItem, "changes" | "pull_request"> | undefined;

/**
 * Nobody has looked yet which branch is checked out there. Only the folder of a
 * project is looked at, and one whose channel was archived is in no answer.
 */
export const isLooking = (
  { kind }: Pick<ProjectFolder, "kind">,
  /** Undefined until there is an answer. */
  about: Pick<WorkItem, "changes"> | "none" | undefined,
): boolean =>
  kind === "project" &&
  (about === undefined ||
    (about !== "none" && about.changes.state === "not_read"));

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
export const commitLabel = ({ open, wasThere }: OnBranch): string =>
  open === undefined && !wasThere
    ? "Commit and open a pull request"
    : "Commit and push";

/** Below the button. Nobody should think that the click commits. */
export const whoCommits = (who: string): string =>
  `${who.charAt(0).toUpperCase()}${who.slice(1)} does it. You see the text first.`;

export const NO_BRANCH =
  "The folder isn't on a branch, so there is nothing to push.";

/**
 * On one line, and with nothing in it that can't be seen or that ends it. A name can
 * have what closes the quotes around it, and spaces that git takes for letters. Then it
 * could go on as a sentence of the user's.
 */
const named = (name: string): string => {
  const plain = unhidden(name, "").replaceAll(/[`\p{Zs}]/gu, (each) =>
    each === " " ? each : `<${nameOf(each)}>`,
  );
  return `\`${plain}\``;
};

/** The names of the two branches and the number are all that is not fixed in it. */
export function commitText(branch: OnBranch): string {
  const { name, base, open, isOwn, wasThere, isSeen } = branch;
  const pushed = isSeen
    ? `the branch ${named(name)}`
    : "the branch that is checked out here";
  const about =
    "If the description of the pull request isn't right any more, tell me what to change.";
  const [what, push] =
    open !== undefined
      ? [`push them to pull request #${open}`, `Push ${pushed}. ${about}`]
      : wasThere
        ? [
            "push them",
            `Push ${pushed}. If there is no pull request for it yet, open one. ${about}`,
          ]
        : [
            "open a pull request",
            `Push ${isOwn ? pushed : "the branch"}, and open the pull request${base === undefined ? "" : ` against ${named(base)}`}. If there is one already, pushing is enough.`,
          ];
  const lines = [
    "Look at all of the changes first, and at how earlier commits and pull requests here are written. Follow that.",
    "Run the checks that this repository asks for, and let its hooks run. Don't skip any. If one fails that has nothing to do with these changes, stop and tell me.",
    "Leave out files that don't belong to this change, and tell me which ones.",
    ...(isOwn
      ? []
      : [
          `The branch is ${named(name)}. If others work from it as well, make a new one for this first.`,
        ]),
    push,
    "Tell me the address of the pull request at the end.",
  ];
  return [
    `Commit the changes in this folder and ${what}.`,
    "",
    ...lines.map((line) => `- ${line}`),
  ].join("\n");
}
