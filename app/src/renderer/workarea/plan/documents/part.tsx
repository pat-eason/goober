// The documents as a part of the plan: the first one, because everything else follows
// from them. This is all that the page of a plan knows of them.

import { NO_SESSION, registerPlanPart, type Watched } from "../parts.ts";
import { planIn, type Shelf, shelfOf } from "./data/documents.ts";
import { OpenedDocument } from "./reader.tsx";
import { Archived, DocumentsGroup, DocumentsPanel } from "./section.tsx";
import { DOCUMENTS, NOUNS } from "./words.ts";

/** Something that is read from the shelf, made once for each of its answers. */
function readFrom<T>(project: string, read: (shelf: Shelf) => T): Watched<T> {
  const { watch, now } = shelfOf(project);
  let last: { of: Shelf; is: T } | undefined;
  return {
    watch,
    now() {
      const shelf = now();
      if (shelf === undefined) return undefined;
      if (last?.of !== shelf) last = { of: shelf, is: read(shelf) };
      return last.is;
    },
  };
}

registerPlanPart({
  id: "documents",
  label: DOCUMENTS.title,
  order: 10,
  nouns: NOUNS,
  hasHeadings: true,
  canBuild: (project, session) =>
    readFrom(project, (shelf) => {
      const here = planIn(shelf, session);
      if (!here.some(({ bytes }) => bytes > 0)) return "no";
      // The text of the only one is on the page, with its buttons.
      return here.length === 1 ? "there" : "yes";
    }),
  covers: (project, session) =>
    readFrom(project, (shelf) => {
      const count = (is: (plan: string | null) => boolean) =>
        shelf.filter(({ plan_session_id }) => is(plan_session_id)).length;
      return {
        here: count((plan) => plan === session),
        none: count((plan) => plan === null),
        others: count((plan) => plan !== null && plan !== session),
      };
    }),
  Panel: DocumentsPanel,
  groups: (project) =>
    readFrom(project, (shelf) => {
      const counts = new Map<string, number>();
      for (const { plan_session_id } of shelf) {
        const plan = plan_session_id ?? NO_SESSION;
        counts.set(plan, (counts.get(plan) ?? 0) + 1);
      }
      return counts;
    }),
  Group: DocumentsGroup,
  Opened: OpenedDocument,
  Rest: ({ project }) => <Archived project={project} plan="all" />,
});
