// On the page of an agent: whether it gets to read and write the documents of a plan.

import type { Agent } from "@goober/protocol";
import { plainName } from "../../../identifiers/names.tsx";
import { setPlanDocuments } from "../../../nav/data/workspace.ts";
import { useFileAccess } from "../../../reading/data.ts";
import { whoGetsIt } from "../../../reading/words.ts";
import { Toggle } from "../../../settings/parts/saved.tsx";
import { SWITCH } from "./words.ts";

export function PlanDocumentsSwitch({
  of: { id, name: named, provider, plan_documents: on },
}: {
  of: Agent;
}) {
  const access = useFileAccess(id);
  const name = plainName(named);
  return (
    <Toggle
      name={SWITCH.name(name)}
      note={
        access?.can_read === "no"
          ? SWITCH.cant(name)
          : on
            ? SWITCH.on(name, whoGetsIt([{ provider, address: null }]))
            : SWITCH.off(name)
      }
      on={on}
      save={(on) => setPlanDocuments(id, on)}
    />
  );
}
