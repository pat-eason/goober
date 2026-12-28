// Everything that a project has in the plans of its sessions, and what is in none
// of them. It is for reading, for changing and for moving things from one plan to
// another. What a plan leads to is about one plan, so it is not here.

import type { Project, Session } from "@goober/protocol";
import { Fragment, useMemo, useSyncExternalStore } from "react";
import { Name, SessionName } from "../../identifiers/names.tsx";
import { newestFirst } from "../../nav/data/arrange.ts";
import { useAll } from "../../nav/data/workspace.ts";
import { placeOf } from "../../nav/places.ts";
import { Icon } from "../../shell/icons.tsx";
import { NO_SESSION, type PlanPart } from "./parts.ts";
import { together } from "./together.ts";

export const BackIcon = () => (
  <Icon>
    <path d="M9.500 4.500 6 8l3.500 3.500" />
  </Icon>
);

export function Everything({
  session: here,
  project,
  parts,
  back,
}: {
  /** In whose tab this is. */
  session: Session;
  project: Project;
  parts: readonly PlanPart[];
  back: () => void;
}) {
  const all = useMemo(
    () => together(parts.map((part) => part.groups(project.id))),
    [parts, project.id],
  );
  const groups = useSyncExternalStore(all.watch, all.now);
  const sessions = useAll("sessions");
  /** Whether a plan has anything, or anything of the part at `at`. */
  const has = (plan: string, at?: number) =>
    groups?.some(
      (counts, part) =>
        (at === undefined || at === part) && (counts.get(plan) ?? 0) > 0,
    ) ?? false;
  // The one that the user comes from is where they look first, and what is in a
  // closed one is what they look for last.
  const others = newestFirst(sessions.values())
    .filter(({ id, project_id }) => project_id === project.id && id !== here.id)
    .sort((a, b) => Number(b.state === "open") - Number(a.state === "open"));
  const shown = [here, ...others].filter(({ id }) => has(id));
  return (
    <>
      <header className="plan-header">
        <button type="button" className="plan-link plan-back" onClick={back}>
          <BackIcon />
          <span>
            Back to <SessionName of={here} /> plan
          </span>
        </button>
        <h2 tabIndex={-1}>
          Everything in <Name of={project.name} />
        </h2>
      </header>
      {shown.map((session) => (
        <Group
          key={session.id}
          parts={parts}
          has={(at) => has(session.id, at)}
          project={project}
          here={here}
          session={session}
          isHere={session.id === here.id}
        />
      ))}
      {has(NO_SESSION) && (
        <Group
          parts={parts}
          has={(at) => has(NO_SESSION, at)}
          project={project}
          here={here}
          session={undefined}
          isHere={false}
        />
      )}
      {groups !== undefined && shown.length === 0 && !has(NO_SESSION) && (
        <p className="plan-none">
          There is nothing in the plan of any session of this project.
        </p>
      )}
      {parts.map(({ id, Rest }) => Rest && <Rest key={id} project={project} />)}
    </>
  );
}

function Group({
  parts,
  has,
  project,
  here,
  session,
  isHere,
}: {
  parts: readonly PlanPart[];
  /** Whether there is anything of the part at this place. */
  has: (at: number) => boolean;
  project: Project;
  here: Session;
  session: Session | undefined;
  isHere: boolean;
}) {
  const id = `plan-group-${session?.id ?? NO_SESSION}`;
  const isOpen =
    project.state === "open" && (session?.state ?? "open") === "open";
  return (
    <section
      className="plan-group"
      aria-labelledby={id}
      data-plan={session?.id ?? NO_SESSION}
    >
      <header className="plan-part-head">
        <h3 id={id}>{session ? <SessionName of={session} /> : "No session"}</h3>
        {isHere && <span className="plan-count">This session</span>}
        {session && !isHere && (
          <>
            {!isOpen && <span className="plan-count">Closed</span>}
            <a className="plan-link" href={placeOf.plan(session.id)}>
              Open its plan
            </a>
          </>
        )}
      </header>
      {session === undefined && (
        <p className="plan-covers plan-group-note">
          These are in no plan. Move one to a session when you want to work on
          it there.
        </p>
      )}
      {parts.map(
        ({ id, label, Group }, at) =>
          has(at) && (
            <Fragment key={id}>
              {parts.length > 1 && <h4>{label}</h4>}
              <Group
                project={project}
                here={here}
                session={session}
                isOpen={isOpen}
              />
            </Fragment>
          ),
      )}
    </section>
  );
}
