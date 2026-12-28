// The way to a question in a plan, from wherever somebody clicks on it. There it is
// opened, with everything that can be done about it.

import type { Decision } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { newestFirst } from "../nav/data/arrange.ts";
import { readAll } from "../nav/data/workspace.ts";
import { goTo, PROJECTS, placeOf } from "../nav/places.ts";
import { addressOf } from "../shell/routes.ts";
import { setOpened } from "../tasks/data/opened.ts";
import { showView } from "../workarea/plan/view.ts";

/** By this a card knows whether somebody has opened it, for each place it is in. */
export const nameIn = (place: string, id: string, state: string): string =>
  `decision/${place}/${id}/${state}`;

let wanted: string | undefined;
const listeners = new Set<() => void>();

function want(id: string | undefined): void {
  wanted = id;
  for (const listener of [...listeners]) listener();
}

/** Whether somebody is on the way to this one. Its row brings it into view. */
export const useWanted = (id: string): boolean =>
  useSyncExternalStore(
    (changed) => {
      listeners.add(changed);
      return () => listeners.delete(changed);
    },
    () => wanted === id,
  );

export const isThereNow = (): void => want(undefined);

/** One that waits is opened there. */
export function goToPlanOf(decision: Decision): void {
  const { id, project_id: project, plan_session_id: plan } = decision;
  // One in no plan is only in the list of everything, which any session shows.
  const session =
    plan ??
    newestFirst(readAll("sessions").values()).find(
      ({ project_id, state }) => project_id === project && state === "open",
    )?.id;
  if (session === undefined) {
    goTo(placeOf.projectPage(project));
    return;
  }
  setOpened(nameIn("plan", id, "waits"), true);
  showView(session, plan === null ? "everything" : "page");
  want(id);
  goTo(addressOf(PROJECTS, "session", session, "plan"));
}
