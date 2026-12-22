// The plan of a session. There is one for each session, and it is called by the
// session's name. It never works and never waits: what waits for the user is
// marked where it was asked.

import type { TabKind } from "@goober/protocol";
import { beginning } from "../../identifiers/names.tsx";
import { readAll, useOne, watchThings } from "../../nav/data/workspace.ts";
import { Confirm } from "../../settings/parts/confirm.tsx";
import "../plan/all.ts";
import { planParts } from "../plan/parts.ts";
import { PlanTab } from "../plan/plan.tsx";
import {
  type ClosingProps,
  fullName,
  type PanelProps,
  registerKind,
  type TabFacts,
} from "./kinds.ts";
import { ownName } from "./names.ts";

const KIND: TabKind = "plan";

function facts(id: string | null): TabFacts {
  const session = readAll("sessions").get(id ?? "");
  const isWriting = planParts().some(({ unsaved }) => unsaved?.has(id ?? ""));
  return {
    name: ownName(session?.title) ?? (beginning(session) || "Untitled session"),
    tail: " plan",
    closes: isWriting ? "asks" : "at_once",
  };
}

function Panel({ id }: PanelProps) {
  const session = useOne("sessions", id ?? "");
  const project = useOne("projects", session?.project_id ?? "");
  if (!session || !project) return null;
  return <PlanTab session={session} project={project} />;
}

const Closing = ({ facts, remove, done }: ClosingProps) => (
  <Confirm
    title={`Close "\u2068${fullName(facts)}\u2069"?`}
    action="Close the tab"
    run={remove}
    close={done}
  >
    <p>
      You have written something here that isn't saved. It stays there until you
      quit Goober.
    </p>
  </Confirm>
);

registerKind({
  kind: KIND,
  facts,
  watch(changed) {
    const stops = [
      watchThings(changed),
      ...planParts().flatMap(({ unsaved }) => unsaved?.watch(changed) ?? []),
    ];
    return () => {
      for (const stop of stops) stop();
    };
  },
  Panel,
  // What was written and how far it was read are kept without it.
  keep: false,
  Closing,
});
