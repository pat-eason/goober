// The plan of a session. There is one for each session, and only that session can
// have it in its tabs, so it needs no other name. It never works and never waits:
// what waits for the user is marked where it was asked.

import type { TabKind } from "@goober/protocol";
import { useOne } from "../../nav/data/workspace.ts";
import { Confirm } from "../../settings/parts/confirm.tsx";
import "../plan/all.ts";
import { planParts } from "../plan/parts.ts";
import { PlanTab } from "../plan/plan.tsx";
import { KIND_WORDS } from "./icon.tsx";
import {
  type ClosingProps,
  fullName,
  type PanelProps,
  registerKind,
  type TabFacts,
} from "./kinds.ts";

const KIND: TabKind = "plan";

function facts(id: string | null): TabFacts {
  const isWriting = planParts().some(({ unsaved }) => unsaved?.has(id ?? ""));
  return { name: KIND_WORDS.plan, closes: isWriting ? "asks" : "at_once" };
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
    const stops = planParts().flatMap(
      ({ unsaved }) => unsaved?.watch(changed) ?? [],
    );
    return () => {
      for (const stop of stops) stop();
    };
  },
  Panel,
  // What was written and how far it was read are kept without it.
  keep: false,
  Closing,
});
