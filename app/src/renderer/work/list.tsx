// One line for each project: its name and branch, what goes on in it, what has
// changed, its pull request, and when something last happened. The whole line leads
// to the project, and what goes on leads to where that is.

import type { Project, WorkItem } from "@goober/protocol";
import type { ReactNode } from "react";
import { ago } from "../home/when.ts";
import { ProjectMark } from "../identifiers/marks.tsx";
import { marked, Name, plainName } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { useUnmade } from "../workspaces/unmade.ts";
import {
  Changes,
  changesSay,
  GoesOnMark,
  hasNone,
  PullRequest,
  PullRequestWords,
} from "./facts.tsx";
import { goThe, goToDrawer } from "./go.ts";
import type { WorkState } from "./state.ts";
import { NONE } from "./words.ts";
import "./work.css";

const full = new Intl.DateTimeFormat("en", {
  dateStyle: "full",
  timeStyle: "short",
});

export interface Line {
  project: Project;
  /** Undefined until it is known, and for one that the engine has just made. */
  item: WorkItem | undefined;
  state: WorkState | undefined;
}

export const WorkList = ({ children }: { children: ReactNode }) => (
  <div className="work-lines">
    <ul className="work-list">{children}</ul>
  </div>
);

/** What is checked out right now, or else the branch that was made for it. */
export function branchOf({ workspace }: Project, item: WorkItem | undefined) {
  const { branch } = workspace;
  if (item?.changes.state === "read") return item.changes.branch ?? undefined;
  return branch === null || branch === "purged" ? undefined : branch.text;
}

/**
 * A shorter way for the pointer. What it says is there for everybody. The keyboard
 * gets to the same place from the page of the project, and has two stops in a line
 * and not four.
 */
const Fact = ({
  title,
  go,
  children,
}: {
  title: string | undefined;
  go: () => void;
  children: ReactNode;
}) => (
  <span className="work-fact">
    {children}
    <button
      type="button"
      aria-hidden="true"
      tabIndex={-1}
      title={title}
      onClick={go}
    />
  </span>
);

/** The line ends with the same one. */
const withoutTime = (words: string, last: string | undefined): string =>
  last !== undefined && words.endsWith(`, ${last}`)
    ? words.slice(0, -last.length - 2)
    : words;

export function WorkLine({
  line: { project, item, state },
  asks,
  now,
}: {
  line: Line;
  /** Goober may ask GitHub about this one. */
  asks: boolean;
  now: number;
}) {
  const branch = branchOf(project, item);
  const last = item && ago(item.last_at, now);
  // Until that is known, nothing is said about a folder that isn't there.
  const { unmade } = useUnmade(project.workspace);
  return (
    <li className="work-line" data-mark={state?.mark}>
      <a className="work-link" href={placeOf.project(project.id)}>
        <ProjectMark color={project.color} icon={project.icon} />
        <span className="work-what">
          <Name of={project.name} />
          {branch !== undefined && (
            <span className="work-branch code" title={marked(branch)}>
              <span className="unseen">, branch </span>
              {marked(branch)}
            </span>
          )}
        </span>
      </a>
      {state === undefined ? (
        <span className="work-state" />
      ) : (
        <button
          type="button"
          className="work-state"
          title={[state.words, state.more].filter(Boolean).join("\n")}
          onClick={() => goThe(state.way, project.id)}
        >
          <GoesOnMark mark={state.mark} isInRow />
          <span className="unseen">{plainName(project.name)}: </span>
          <span className="work-says">
            <span className="work-words">{withoutTime(state.words, last)}</span>
            {state.more !== undefined && (
              <>
                <span className="unseen">, </span>
                <bdi className="work-more">{marked(state.more)}</bdi>
              </>
            )}
          </span>
        </button>
      )}
      <span className="work-facts">
        {item && (
          <>
            {hasNone(item, project) && (
              // The same in most lines would hide those that have some.
              <span className="unseen">{NONE}</span>
            )}
            {!hasNone(item, project) && unmade !== undefined && (
              <Fact
                title={changesSay(item, project, now, unmade)}
                go={() => goToDrawer(project.id, "changes")}
              >
                <Changes
                  item={item}
                  project={project}
                  now={now}
                  unmade={unmade}
                />
              </Fact>
            )}
            <PullRequest item={item} asks={asks} now={now}>
              {(glance, number) => (
                <Fact
                  title={glance.said}
                  go={() => goToDrawer(project.id, "pull_request")}
                >
                  <PullRequestWords glance={glance} number={number} />
                </Fact>
              )}
            </PullRequest>
          </>
        )}
      </span>
      {item ? (
        <time
          className="work-time soft"
          dateTime={new Date(item.last_at).toISOString()}
          title={full.format(item.last_at)}
        >
          {last}
        </time>
      ) : (
        <span className="work-time" />
      )}
    </li>
  );
}
