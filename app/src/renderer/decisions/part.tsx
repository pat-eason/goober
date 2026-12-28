// The decisions as a part of the plan. This is all that the page of a plan knows
// of them.

import {
  NO_SESSION,
  registerPlanPart,
  type Watched,
} from "../workarea/plan/parts.ts";
import { type Board, boardOf, isThere } from "./data/decisions.ts";
import { hasUnsaved, watch } from "./data/drafts.ts";
import { AddDecision, DecisionsPanel, DroppedOnes } from "./section.tsx";
import { DECISIONS, NOUNS } from "./words.ts";

/** Something that is read from the board, made once for each of its answers. */
function readFrom<T>(project: string, read: (board: Board) => T): Watched<T> {
  const { watch, now } = boardOf(project);
  let last: { of: Board; is: T } | undefined;
  return {
    watch,
    now() {
      const board = now();
      if (board === undefined) return undefined;
      if (last?.of !== board) last = { of: board, is: read(board) };
      return last.is;
    },
  };
}

registerPlanPart({
  id: "decisions",
  label: DECISIONS.title,
  // Before the tasks, because what is to be done follows from it.
  order: 20,
  nouns: NOUNS,
  covers: (project, session) =>
    readFrom(project, (board) => {
      const all = board.filter(isThere);
      const count = (is: (plan: string | null) => boolean) =>
        all.filter(({ plan_session_id }) => is(plan_session_id)).length;
      return {
        here: count((plan) => plan === session),
        none: count((plan) => plan === null),
        others: count((plan) => plan !== null && plan !== session),
      };
    }),
  Head: AddDecision,
  Panel: DecisionsPanel,
  groups: (project) =>
    readFrom(project, (board) => {
      const counts = new Map<string, number>();
      for (const { plan_session_id } of board) {
        const plan = plan_session_id ?? NO_SESSION;
        counts.set(plan, (counts.get(plan) ?? 0) + 1);
      }
      return counts;
    }),
  Group: (props) => <DecisionsPanel {...props} isAll />,
  Rest: ({ project }) => (
    <DroppedOnes
      project={project}
      plan="all"
      isOpen={project.state === "open"}
    />
  ),
  unsaved: { has: hasUnsaved, watch },
});
