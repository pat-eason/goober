// Where a task or a decision can go: to the plan of any open session of its
// project, or out of all of them.

import type { Project, Session } from "@goober/protocol";
import type { ReactNode } from "react";
import { beginning, SessionName } from "../identifiers/names.tsx";
import { newestFirst } from "../nav/data/arrange.ts";
import { useAll } from "../nav/data/workspace.ts";
import { ownName } from "../workarea/kinds/names.ts";
import { type Anchor, Menu, type MenuItem } from "../workarea/menu.tsx";
import type { Plan } from "./data/lists.ts";
import { planName } from "./data/move.ts";
import { MOVE } from "./words.ts";

interface Places {
  /** The other sessions that can take one, the newest first. */
  open: readonly Session[];
  /** Whether there are some that can't. */
  hasClosed: boolean;
}

export function usePlaces(project: Project, plan: Plan): Places {
  const others = newestFirst(useAll("sessions").values()).filter(
    ({ id, project_id }) => project_id === project.id && id !== plan,
  );
  const open = others.filter(({ state }) => state === "open");
  return { open, hasClosed: open.length < others.length };
}

/** Whether there is anywhere to go. */
export const canMove = (project: Project, plan: Plan, { open }: Places) =>
  project.state === "open" && (plan !== null || open.length > 0);

export function MoveMenu({
  label,
  title,
  plan,
  places: { open, hasClosed },
  at,
  move,
  close,
}: {
  /** For a screen reader: what is moved here. */
  label: string;
  /** The same for everybody else, above the places. */
  title: ReactNode;
  /** Where it is. */
  plan: Plan;
  places: Places;
  at: Anchor;
  move: (to: Plan) => void;
  close: () => void;
}) {
  const items = open.map(
    (session): MenuItem => ({
      id: session.id,
      name:
        ownName(session.title) ?? (beginning(session) || "Untitled session"),
      shown: <SessionName of={session} />,
      run: () => move(session.id),
    }),
  );
  if (plan !== null)
    items.push({
      id: "none",
      name: MOVE.noSession,
      run: () => move(null),
    });
  return (
    <Menu
      at={at}
      label={label}
      title={title}
      groups={[{ title: MOVE.from(planName(plan)), items }]}
      {...(hasClosed ? { note: MOVE.onlyOpen } : {})}
      close={close}
    />
  );
}
