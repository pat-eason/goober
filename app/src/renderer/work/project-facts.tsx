// The page of a project begins with these: its branch, what goes on, what has
// changed and the pull request. Each of them leads to where it is. Below them is
// everything that runs, once that is more than one.

import type { Project } from "@goober/protocol";
import type { ReactNode } from "react";
import { marked } from "../identifiers/names.tsx";
import { runWords, withTool } from "../running/words.ts";
import { CopyButton } from "../settings/parts/copy.tsx";
import { Section } from "../settings/parts/parts.tsx";
import { useRuns } from "../workarea/data/runs.ts";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { fullName, useFacts } from "../workarea/kinds/kinds.ts";
import { StateMark } from "../workarea/state-mark.tsx";
import {
  Changes,
  GoesOnMark,
  PullRequest,
  PullRequestWords,
} from "./facts.tsx";
import { goThe, goToDrawer } from "./go.ts";
import { useGoingOn } from "./going-on.ts";
import { useWork } from "./lines.ts";
import { branchOf } from "./list.tsx";
import { changeWords } from "./words.ts";
import "../running/running.css";
import "./work.css";

/** `about` is what there is to say about it in full, below it. */
function Fact({
  name,
  about,
  go,
  end,
  children,
}: {
  name: string;
  about?: string | undefined;
  /** Nothing for what is nowhere else. */
  go?: () => void;
  end?: ReactNode;
  children: ReactNode;
}) {
  const inside = (
    <>
      <span className="fact-name">{name}</span>
      <span className="fact-what">{children}</span>
      {about !== undefined && <span className="fact-about">{about}</span>}
    </>
  );
  return (
    <li className="fact">
      {go === undefined ? (
        <span className="fact-box">{inside}</span>
      ) : (
        <button type="button" className="fact-box" onClick={go}>
          {inside}
        </button>
      )}
      {end}
    </li>
  );
}

export function ProjectFacts({ project }: { project: Project }) {
  const { lineOf, now } = useWork();
  const { item, state } = lineOf(project);
  const branch = branchOf(project, item);
  const { id } = project;
  return (
    <ul className="project-facts" aria-label="Where it stands">
      {branch !== undefined && (
        <Fact
          name="Branch"
          end={
            <CopyButton
              label="Copy the name of the branch"
              what={() => {
                const text = marked(branch);
                return { text, named: text !== branch };
              }}
            />
          }
        >
          <span className="fact-branch code" title={marked(branch)}>
            {marked(branch)}
          </span>
        </Fact>
      )}
      {state !== undefined && (
        <Fact
          name="Going on"
          about={state.more && marked(state.more)}
          go={() => goThe(state.way, id)}
        >
          <GoesOnMark mark={state.mark} />
          <span>{state.words}</span>
        </Fact>
      )}
      {item && (
        <Fact
          name="Changes"
          about={changeWords(item.changes, project).about}
          go={() => goToDrawer(id, "changes")}
        >
          <Changes item={item} project={project} now={now} />
        </Fact>
      )}
      {item && !item.pr_status_on && (
        <Fact
          name="Pull request"
          about="Goober doesn't ask GitHub about this project."
          go={() => goToDrawer(id, "pull_request")}
        >
          <span className="soft">Off</span>
        </Fact>
      )}
      {item && (
        <PullRequest item={item} asks now={now}>
          {(glance, number) => (
            <Fact name="Pull request" go={() => goToDrawer(id, "pull_request")}>
              <PullRequestWords glance={glance} number={number} />
            </Fact>
          )}
        </PullRequest>
      )}
    </ul>
  );
}

/** Nothing for a single one: that is what goes on, and it stands above. */
export function RunningNow({ project: { id } }: { project: Project }) {
  const { runs, terminals } = useGoingOn()(id);
  const known = useRuns();
  const factsOf = useFacts();
  const { now } = useWork();
  const all = [
    ...runs.map((run) => ({ kind: "coding_run" as const, id: run.id })),
    ...terminals.map((id) => ({ kind: "terminal" as const, id })),
  ];
  if (all.length < 2) return null;
  return (
    <Section title="Running now">
      <ul className="running-now">
        {all.map((each) => {
          const facts = factsOf(each.kind, each.id);
          const run = known.get(each.id);
          return (
            <li key={each.id}>
              <button
                type="button"
                className="running-one"
                onClick={() => goThe(each, id)}
              >
                <span className="running-icon">
                  <KindIcon kind={each.kind} />
                  <StateMark mark={undefined} works={facts.works} />
                </span>
                <bdi className="name">{marked(fullName(facts))}</bdi>
                {run && (
                  <span className="soft">
                    {withTool(runWords(run, undefined, now), facts.given?.by)}
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </Section>
  );
}
