// The facts about the work in a project, each on its own: what goes on, what has
// changed, and the pull request. The rows and the page of a project are made of them.

import type { Project, WorkItem } from "@goober/protocol";
import type { ReactNode } from "react";
import { Lines } from "../drawer/lines.tsx";
import { usePullRequest } from "../drawer/pull-request/data/open.ts";
import type { Known } from "../drawer/pull-request/data/status.ts";
import { type Glance, glanceOf } from "../drawer/pull-request/glance.ts";
import { Mark as PrMark } from "../drawer/pull-request/marks.tsx";
import "../drawer/pull-request/pull-request.css";
import { Mark } from "../workarea/state-mark.tsx";
import type { WorkState } from "./state.ts";
import { agedWords, changeWords, files, NONE } from "./words.ts";

/** Beside its words. News has the ring of the list on Home. */
export function GoesOnMark({
  mark,
  isInRow = false,
}: {
  mark: WorkState["mark"];
  /** Without one its place is empty, so that the words of all rows are in line. */
  isInRow?: boolean;
}) {
  if (mark === undefined)
    return isInRow ? (
      <span className="goes-on-mark" aria-hidden="true" />
    ) : null;
  return (
    <span className="goes-on-mark">
      {mark === "news" ? (
        <span className="waiting-state" aria-hidden="true" />
      ) : (
        <Mark state={mark} />
      )}
    </span>
  );
}

const agedOf = ({ changes }: WorkItem, now: number) =>
  changes.state === "read" ? agedWords(changes.read_at, now) : undefined;

/** In full, for a tooltip. */
export function changesSay(
  item: WorkItem,
  project: Project,
  now: number,
  unmade?: boolean,
): string | undefined {
  const { said } = changeWords(item.changes, project, unmade);
  const aged = agedOf(item, now);
  return (aged === undefined ? said : `${said} Checked ${aged}.`) || undefined;
}

/** Goober has looked, and nothing has changed. */
export const hasNone = ({ changes }: WorkItem, project: Project): boolean =>
  changeWords(changes, project).word === NONE;

export function Changes({
  item,
  project,
  now,
  unmade = false,
}: {
  item: WorkItem;
  project: Project;
  now: number;
  /** Git could never make its folder. */
  unmade?: boolean;
}) {
  const { changes } = item;
  const { word } = changeWords(changes, project, unmade);
  const isRead = changes.state === "read";
  const aged = agedOf(item, now);
  return (
    <span
      className="work-changes"
      title={changesSay(item, project, now, unmade)}
    >
      {word !== undefined && <span className="soft">{word}</span>}
      {word === undefined && isRead && (
        <>
          <span className="soft">{files(changes.files, changes.is_all)}</span>
          <Lines added={changes.added} removed={changes.removed} />
        </>
      )}
      {aged !== undefined && <span className="work-age">{aged}</span>}
    </span>
  );
}

const pullOf = ({ status }: Known): number | undefined =>
  status?.state === "read" ? status.pull_request?.number : undefined;

/** `asks` has Goober keep it new, which only a few can have at a time. */
export function PullRequest({
  item,
  asks,
  now,
  children,
}: {
  item: WorkItem;
  asks: boolean;
  now: number;
  children: (glance: Glance, number: number | undefined) => ReactNode;
}) {
  if (!item.pr_status_on) return null;
  return asks ? (
    <Watched folder={item.folder_id} remembered={known(item)} now={now}>
      {children}
    </Watched>
  ) : (
    shown(known(item), now, children)
  );
}

type Draw = (glance: Glance, number: number | undefined) => ReactNode;

const known = ({ pull_request: read }: WorkItem): Known => ({
  status: read === null ? undefined : { state: "read", ...read },
  problem: undefined,
  doubt: undefined,
  isLooking: false,
  freeAt: undefined,
});

function shown(what: Known, now: number, draw: Draw): ReactNode {
  const glance = glanceOf(what, now);
  return glance && draw(glance, pullOf(what));
}

function Watched({
  folder,
  remembered,
  now,
  children,
}: {
  folder: string;
  remembered: Known;
  now: number;
  children: Draw;
}) {
  const [watched] = usePullRequest(folder, false);
  // Until the engine has answered it is as it was.
  const what = watched.status === undefined ? remembered : watched;
  return shown(what, now, children);
}

export const PullRequestWords = ({
  glance: { mark, word, said, isSure },
  number,
}: {
  glance: Glance;
  number: number | undefined;
}) => (
  <span className="work-pr" data-sure={isSure || undefined} title={said}>
    <PrMark of={mark} />
    <span>
      <span className="unseen">Pull request </span>
      {number !== undefined && <span className="soft">#{number} </span>}
      {word}
    </span>
  </span>
);
