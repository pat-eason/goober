// How the pull request is, in the top bar, for as long as a session of its project is
// on display. It is there only where the user has turned that on and there is one to
// look for.

import type { ProjectFolder } from "@goober/protocol";
import { usePullRequest } from "./data/open.ts";
import { glanceOf, useNow } from "./glance.ts";
import { Mark, PullRequestIcon } from "./marks.tsx";
import { PULL_REQUEST } from "./words.ts";

export function PullRequestButton({
  folder,
  isShown,
  drawer,
  press,
}: {
  folder: ProjectFolder;
  /** The drawer is open on it. */
  isShown: boolean;
  /** The id of the drawer while it is open. */
  drawer: string | undefined;
  press: () => void;
}) {
  const [known] = usePullRequest(folder.id, false);
  const glance = glanceOf(known, useNow());
  if (glance === undefined) return null;
  const { mark, word, said, isSure } = glance;
  return (
    <button
      type="button"
      className="pr-button"
      data-sure={isSure || undefined}
      aria-label={`${PULL_REQUEST}: ${said}`}
      aria-expanded={isShown}
      aria-controls={drawer}
      title={`${PULL_REQUEST}: ${said}`}
      onClick={press}
    >
      <PullRequestIcon />
      <Mark of={mark} />
      <span className="pr-button-word">{word}</span>
    </button>
  );
}
