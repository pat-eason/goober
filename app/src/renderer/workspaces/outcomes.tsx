// What came of the last thing that was done with the folder of a project. The
// engine says it once, in its answer, and some of it is nowhere else: what a new
// folder lacks, and the branch that was made for commits on none. So it stays
// until the user puts it away.

import type {
  Project,
  RecoveredLost,
  WorkspaceRecovery,
  WorkspaceState,
} from "@goober/protocol";
import type { ReactNode } from "react";
import { create } from "zustand";
import { marked } from "../identifiers/names.tsx";
import { announce, keepFocus } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { DRAG_IT_BACK } from "./words.ts";

type Outcome =
  | { did: "recovered"; how: WorkspaceRecovery; branch: string }
  | { did: "trashed"; place: string | null; rescued: string | null }
  | { did: "forgotten"; rescued: string | null };

const useOutcomes = create<Readonly<Record<string, Outcome | undefined>>>()(
  () => ({}),
);

/** By project. Replaces what was said before. */
export const tell = (project: string, outcome: Outcome | undefined): void =>
  useOutcomes.setState({ [project]: outcome });

const LOST: Readonly<Record<RecoveredLost, string>> = {
  uncommitted_changes: "changes that weren't committed",
  untracked_files: "new files that git didn't know",
  ignored_files: "ignored files, such as .env and installed packages",
};

const GONE: readonly WorkspaceState[] = ["missing", "trashed", "forgotten"];

const list = new Intl.ListFormat("en");

const Rescued = ({ branch }: { branch: string | null }) =>
  branch !== null && (
    <p>
      Commits that were on no branch are now on{" "}
      <bdi className="path">{marked(branch)}</bdi>.
    </p>
  );

function words(outcome: Outcome): [title: string, rest: ReactNode] {
  if (outcome.did === "trashed")
    return [
      "Moved to the Trash",
      <>
        {outcome.place === null && (
          <p>macOS didn't say where in the Trash it is. {DRAG_IT_BACK}</p>
        )}
        <Rescued branch={outcome.rescued} />
      </>,
    ];
  if (outcome.did === "forgotten")
    return [
      "Goober gave this folder up",
      <Rescued key="rescued" branch={outcome.rescued} />,
    ];
  const { how, branch } = outcome;
  switch (how.outcome) {
    case "returned":
      return ["The folder is back", <p key="all">Nothing in it changed.</p>];
    case "reattached":
      return [
        "The folder is back",
        <p key="all">
          Its files are as they were, also those you hadn't committed. What was
          staged isn't staged any more.
          {how.branch_moved === true &&
            " The branch got other commits meanwhile, so git shows more changes than you made."}
          {how.branch_moved === null &&
            " Goober can't tell whether the branch got other commits meanwhile."}
        </p>,
      ];
    case "made":
      return [
        "The workspace is there",
        <p key="all">
          It is on the branch <bdi className="path">{marked(branch)}</bdi>, as
          you asked for it.
        </p>,
      ];
    case "recreated":
      return [
        "There is a new folder",
        <>
          <p>
            It has the last commit of{" "}
            <bdi className="path">{marked(branch)}</bdi>.
            {how.recovered_lost.length > 0 &&
              ` Not in it: ${list.format(how.recovered_lost.map((each) => LOST[each]))}.`}
          </p>
          <Rescued branch={how.rescued} />
        </>,
      ];
  }
}

export function OutcomeNote({
  project: {
    id: project,
    workspace: { state },
  },
}: {
  project: Project;
}) {
  const outcome = useOutcomes((all) => all[project]);
  if (outcome === undefined) return null;
  // What is said about a folder that has gone again would only confuse.
  if (outcome.did === "recovered" && GONE.includes(state)) return null;
  const [title, rest] = words(outcome);
  return (
    <section className="card" aria-label={title} data-outcome={outcome.did}>
      <div className="outcome" role="status">
        <p className="about-name">{title}</p>
        {rest}
      </div>
      <Button
        weight="quiet"
        onClick={() => {
          tell(project, undefined);
          announce("");
          keepFocus();
        }}
      >
        Close
      </Button>
    </section>
  );
}
