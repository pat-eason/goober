// From one piece of work to the next with a key, in the order of the sidebar. It
// works on every screen, also where the sidebar shows something else.

import type { Session } from "@goober/protocol";
import { useMemo } from "react";
import { parseRoute } from "../shell/routes.ts";
import { useKeys } from "../workarea/keyboard.ts";
import { type Stop, stopFrom, stopsOf, tree } from "./data/arrange.ts";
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
  const stops = useMemo(
    () => stopsOf(tree(channels, projects, sessions)),
    [channels, projects, sessions],
  );
  const go = (by: 1 | -1) => {
    const stop = stopFrom(stops, here(sessions), by);
    if (stop)
      goTo(
        stop.session === undefined
          ? placeOf.newIn(stop.project)
          : placeOf.session(stop.session),
      );
  };
  useKeys({ next_session: () => go(1), previous_session: () => go(-1) }, false);
  return null;
}
