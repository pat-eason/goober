// From one piece of work to the next with a key, in the order of the sidebar and
// past what is folded there. It works on every screen, also where the sidebar shows
// something else.

import type { Session } from "@goober/protocol";
import { useMemo } from "react";
import { parseRoute } from "../shell/routes.ts";
import { useKeys } from "../workarea/keyboard.ts";
import { type Stop, shownOf, stopFrom, stopsOf, tree } from "./data/arrange.ts";
import { useFolded } from "./data/folds.ts";
import { useAll } from "./data/workspace.ts";
import { goTo, PROJECTS, placeOf } from "./places.ts";

/**
 * By the address as it is now, and not as it was when something was drawn last:
 * two quick presses are two steps.
 */
function here(sessions: ReadonlyMap<string, Session>): Partial<Stop> {
  const { screen, rest } = parseRoute(window.location.hash);
  const [kind, id = ""] = screen === PROJECTS ? rest : [];
  if (kind === "project") return { project: id };
  const project = kind === "session" && sessions.get(id)?.project_id;
  return project ? { project, session: id } : {};
}

export function WayAround() {
  const channels = useAll("channels");
  const projects = useAll("projects");
  const sessions = useAll("sessions");
  const folded = useFolded();
  const branches = useMemo(
    () => tree(channels, projects, sessions),
    [channels, projects, sessions],
  );
  const go = (by: 1 | -1) => {
    const from = here(sessions);
    const stop = stopFrom(stopsOf(shownOf(branches, folded, from)), from, by);
    if (stop === undefined) return;
    const { project, session } = stop;
    if (session !== undefined) goTo(placeOf.session(session));
    // One that is folded is one step: it goes on where the user was last in it.
    else goTo((folded.has(project) ? placeOf.project : placeOf.newIn)(project));
  };
  useKeys({ next_session: () => go(1), previous_session: () => go(-1) }, false);
  return null;
}
