// On the page of an agent: whether it gets to read and write the documents of a plan.

import type { Agent } from "@goober/protocol";
import { plainName } from "../../../identifiers/names.tsx";
import { setPlanDocuments } from "../../../nav/data/workspace.ts";
import { TRAINING_ID, Training } from "../../../reading/ask.tsx";
import { useFileAccess, useMayTrain } from "../../../reading/data.ts";
import { whoGetsIt } from "../../../reading/words.ts";
import { Toggle } from "../../../settings/parts/saved.tsx";
import { SWITCH } from "./words.ts";

export function PlanDocumentsSwitch({
  of: { id, name: named, provider, plan_documents: on },
}: {
  of: Agent;
}) {
  const access = useFileAccess(id);
  const places = [{ provider, address: null }];
  const training = useMayTrain(places);
  const name = plainName(named);
  return (
    <Toggle
      name={SWITCH.name(name)}
      note={
        access?.can_read === "no"
          ? SWITCH.cant(name)
          : on
            ? SWITCH.on(name, whoGetsIt(places))
            : SWITCH.off(name)
      }
      end={<Training text={training} />}
      on={on}
      // As with files: nobody says yes before they could see what for.
      disabled={training === undefined && !on}
      aria-describedby={training ? TRAINING_ID : undefined}
      save={(on) => setPlanDocuments(id, on)}
    />
  );
}
