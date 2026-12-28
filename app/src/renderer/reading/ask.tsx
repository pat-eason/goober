// The question whether agents may read the files of a project, and the same as a
// switch. A project that was there before this is asked about once, above the field,
// and until there is an answer no agent is given anything to read with.

import type { Project } from "@goober/protocol";
import { Bar } from "../chat/bar.tsx";
import { plainName } from "../identifiers/names.tsx";
import { setAgentReading, useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { toast } from "../settings/parts/messages.ts";
import { About, Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { Toggle } from "../settings/parts/saved.tsx";
import { WaitingDot } from "../shell/icons.tsx";
import { useOffered, useProjectReading } from "./data.ts";
import {
  AFTER_READING,
  ANSWERED,
  ASK_READ,
  LET_READ,
  WHY_THAT_MATTERS,
  whatItMeans,
  whyNot,
} from "./words.ts";

/**
 * Whether there is something to ask. Nobody is asked before Goober can say who gets
 * what is read, or when none of the agents here can read anything.
 */
export function useAsksToRead(project: Project | undefined) {
  const isOpen =
    project?.agent_reading === "not_told" && project.state === "open";
  const reading = useProjectReading(isOpen ? project.id : undefined);
  return isOpen && reading && reading.places.length > 0
    ? reading.places
    : undefined;
}

export function ReadingQuestion({
  project: { id, name },
  places,
}: {
  project: Project;
  places: NonNullable<ReturnType<typeof useAsksToRead>>;
}) {
  const { busy, problem, run } = useAction("Not changed.");
  const answer = (on: boolean) =>
    void run(async () => {
      await setAgentReading(id, on);
      toast({
        text: ANSWERED[on ? "yes" : "no"](plainName(name)),
        link: { label: ANSWERED.where, href: placeOf.projectSettings(id) },
      });
    });
  return (
    <Bar kind="reading">
      <div className="bar-text">
        <p className="bar-title">
          <WaitingDot />
          <span>{ASK_READ}</span>
        </p>
        <p className="soft">{whatItMeans(places)}</p>
      </div>
      <div className="buttons">
        <Button weight="main" busy={busy} onClick={() => answer(true)}>
          Let them read
        </Button>
        <Button busy={busy} onClick={() => answer(false)}>
          Don't
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Bar>
  );
}

/** In the settings of a project. */
export function ReadingSetting({
  project: { id, agent_reading },
  disabled,
}: {
  project: Project;
  disabled: boolean;
}) {
  const reading = useProjectReading(id);
  const agents = useAll("agents");
  const cant = reading?.agents.filter(({ can_read }) => can_read === "no");
  return (
    <Toggle
      name={LET_READ}
      note={
        reading && (
          <>
            {whatItMeans(reading.places)}
            {cant?.map((each) => (
              <span key={each.agent_id} className="reading-cant">
                {whyNot(plainName(agents.get(each.agent_id)?.name), each)}
              </span>
            ))}
          </>
        )
      }
      on={agent_reading === "on"}
      // Nobody says yes before they could see who gets it.
      disabled={disabled || reading === undefined}
      save={(on) => setAgentReading(id, on)}
    />
  );
}

/** In the form for a new project, where nothing is saved before all of it is. */
export function ReadingChoice({
  channel,
  value,
  onChoose,
}: {
  /** Its agents come with it. Undefined for one that is made with the project. */
  channel: string | undefined;
  value: boolean;
  onChoose: (on: boolean) => void;
}) {
  const places = useOffered(channel);
  return (
    <div className="row toggle">
      <label>
        <input
          type="checkbox"
          checked={value}
          onChange={({ target }) => onChoose(target.checked)}
        />
        <About name={LET_READ} note={whatItMeans(places)} />
      </label>
    </div>
  );
}

/** Beside a task or a question that an agent wrote after files were read. */
export const AfterReading = ({ goesOn = false }: { goesOn?: boolean }) => (
  <span title={WHY_THAT_MATTERS}>
    {goesOn ? ", written after reading files" : AFTER_READING}
  </span>
);
