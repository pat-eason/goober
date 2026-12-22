// The session itself: its main line. It has a tab in every layout of a session,
// and one that is never closed. Before the first message there is no session yet,
// and the tab is where it begins.

import { beginning } from "../../identifiers/names.tsx";
import { readAll, useOne, watchThings } from "../../nav/data/workspace.ts";
import { NewSession } from "../../session/new.tsx";
import { doingIn, MAIN, watchThreads } from "../../threads/data/threads.ts";
import { MainLine } from "../../threads/session.tsx";
import { type PanelProps, registerKind } from "./kinds.ts";
import { ownName } from "./names.ts";

function Panel({ id, project: here, turned }: PanelProps) {
  const session = useOne("sessions", id ?? "");
  const project = useOne("projects", session?.project_id ?? here ?? "");
  if (project === undefined) return null;
  if (id === null) return <NewSession project={project} turned={turned} />;
  if (session === undefined) return null;
  return <MainLine session={session} project={project} turned={turned} />;
}

registerKind({
  kind: "session",
  facts(id) {
    const session = readAll("sessions").get(id ?? "");
    const name =
      id === null
        ? "New session"
        : (ownName(session?.title) ??
          (beginning(session) || "Untitled session"));
    return {
      name,
      works: id !== null && doingIn(id).get(MAIN) === "writing",
      closes: "never",
    };
  },
  watch(changed) {
    const stops = [watchThings(changed), watchThreads(changed)];
    return () => {
      for (const stop of stops) stop();
    };
  },
  Panel,
  // What was written and how far it was read are kept without it.
  keep: false,
  stays: "This is the session itself, so its tab stays.",
});
