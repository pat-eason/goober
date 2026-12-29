// In the header of a session: how much its plan has, and the way there. What an
// agent suggests adds to a number here and to nothing else.

import type { Session } from "@goober/protocol";
import { placeOf } from "../nav/places.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { openPlan } from "../workarea/plan/open.ts";
import { planIn, useTasks } from "./data/lists.ts";
import { NOUNS, PLAN, planTip } from "./words.ts";
import "./tasks.css";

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
        onClick={(event) => {
          if (event.metaKey || event.ctrlKey || event.shiftKey) return;
          event.preventDefault();
          openPlan(session.id);
        }}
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
