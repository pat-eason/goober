// "Commit and open a pull request": below the list of changes, at the end of looking
// through them, and where there is no pull request yet. It opens the page on which
// the text for the tool is read, and nothing goes before the user has sent it there.

import type { Project, ProjectFolder, ReviewSend } from "@goober/protocol";
import { useId } from "react";
import type { OpenFolder } from "../drawer/data/open.ts";
import { Button } from "../settings/parts/parts.tsx";
import { useOverview } from "../work/data.ts";
import {
  branchOf,
  commitLabel,
  commitText,
  hasWork,
  isAllThere,
  isLooking,
  NO_BRANCH,
  whoCommits,
} from "./commit.ts";
import { useReviewList } from "./data/reviews.ts";
import { askToSendText } from "./send/asking.ts";
import { useToolNames } from "./send/recipient.ts";
import { SOME_TOOL } from "./words.ts";

interface CommitProps {
  open: OpenFolder;
  project: Project;
  folder: ProjectFolder;
  /** The session that the user is in. */
  session: string | undefined;
  /** Whether the user sees a list of files that have changed. */
  hasChanges?: boolean;
}

/** One that waits is in the drawer, with what cancels it. */
const waits = ({ source, state }: ReviewSend): boolean =>
  source === "note" && state === "queued";

/** Undefined while there is nothing that could be committed or pushed. */
function useCommit(props: CommitProps) {
  const { open, project, folder, session, hasChanges = false } = props;
  const overview = useOverview();
  const item = overview?.items.find((it) => it.folder_id === folder.id);
  const isAsked = useReviewList(open)?.sends.some(waits) ?? false;
  const who = useToolNames(project, folder)() ?? SOME_TOOL;
  const branch = branchOf(folder, item);
  const isNeeded = (hasChanges || hasWork(item)) && !isAllThere(item);
  if (!isNeeded || isAsked || branch === undefined) return undefined;
  // The list of files can be there first. The text is fixed once it is open, and it
  // has to name the branch.
  if (isLooking(folder, overview && (item ?? "none"))) return undefined;
  if (branch === null) return { who, branch };
  const press = () =>
    askToSendText(
      { project, folder, session },
      commitLabel(branch),
      commitText(branch),
    );
  return { who, branch, press };
}

/** In the drawer, below what it is about. */
export function CommitPart(props: CommitProps) {
  const says = useId();
  const commit = useCommit(props);
  if (commit === undefined) return null;
  const { branch, press, who } = commit;
  return (
    <div className="review-commit">
      {branch && (
        <Button aria-describedby={says} onClick={press}>
          {commitLabel(branch)}
        </Button>
      )}
      <p id={says} className="soft">
        {branch ? whoCommits(who) : NO_BRANCH}
      </p>
    </div>
  );
}

/**
 * Above the last file, once all of them are viewed. Not while the drawer beside it
 * has the same button: see review.css.
 */
export function CommitButton(props: CommitProps) {
  const commit = useCommit(props);
  if (!commit?.branch) return null;
  return (
    <span className="view-commit">
      <Button onClick={commit.press}>{commitLabel(commit.branch)}</Button>
    </span>
  );
}
