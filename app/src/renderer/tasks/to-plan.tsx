// In the header of a session: how much its plan has, and the way there. What an
// agent suggests adds to a number here and to nothing else.

import type { Session } from "@goober/protocol";
import type { MouseEvent } from "react";
import { placeOf } from "../nav/places.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { openPlan } from "../workarea/plan/open.ts";
import { planIn, useTasks } from "./data/lists.ts";
import { NOUNS, PLAN, planTip } from "./words.ts";
import "./tasks.css";

/** Another window is what the keys are for, and the browser does that. */
const toPlan = (session: string) => (event: MouseEvent) => {
  if (event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  openPlan(session);
};

/** In a sentence: the same way, by the name and the mark that it has at the top. */
export const PlanInWords = ({ session }: { session: string }) => (
  <a href={placeOf.plan(session)} onClick={toPlan(session)}>
    <KindIcon kind="plan" />
    {PLAN}
  </a>
);

export function ToPlan({ session }: { session: Session }) {
  const list = useTasks(session.project_id);
  if (list === undefined) return null;
  const { tasks, suggestions } = planIn(list, session.id);
  const [count, waiting] = [tasks.length, suggestions.length];
  const tip = planTip(count, waiting);
  return (
    <span className="to-plan">
      <ButtonLink
        weight="quiet"
        data-slash="plan"
        title={tip}
        aria-label={`${PLAN}: ${tip}`}
        href={placeOf.plan(session.id)}
        onClick={toPlan(session.id)}
      >
        <KindIcon kind="plan" />
        {count === 0 ? (
          <span className="to-plan-word">{PLAN}</span>
        ) : (
          <span>
            {count.toLocaleString("en")}
            <span className="to-plan-word"> {NOUNS[count === 1 ? 0 : 1]}</span>
          </span>
        )}
        {waiting > 0 && (
          // In words it is in the name of the link, and "+2" is no part of what
          // somebody would call it by.
          <span
            className="to-plan-new"
            data-new={`+${waiting.toLocaleString("en")}`}
          />
        )}
      </ButtonLink>
    </span>
  );
}
