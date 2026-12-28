// The question whether agents may read the files of a project, and the same as a
// switch. A project that was there before this is asked about once, above the field,
// and until there is an answer no agent is given anything to read with.

import type { AgentFiles, Project } from "@goober/protocol";
import { Bar } from "../chat/bar.tsx";
import { MayTrain } from "../chatgpt/notice.tsx";
import { plainName } from "../identifiers/names.tsx";
import { setAgentReading, useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { toast } from "../settings/parts/messages.ts";
import { About, Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { Toggle } from "../settings/parts/saved.tsx";
import { WaitingDot } from "../shell/icons.tsx";
import { useMayTrain, useOffered, useProjectReading } from "./data.ts";
import {
  AFTER_READING,
  ANSWERED,
  ASK_READ,
  LET_READ,
  WHY_THAT_MATTERS,
  whatItMeans,
  whoReads,
  whyNot,
} from "./words.ts";
import "./reading.css";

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
  const training = useMayTrain(places);
  if (training === undefined) return null;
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
        {training !== null && (
          <p className="soft may-train">
            <MayTrain text={training} />
          </p>
        )}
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
  const training = useMayTrain(reading?.places);
  const agents = useAll("agents");
  const nameOf = ({ agent_id }: AgentFiles) =>
    plainName(agents.get(agent_id)?.name);
  const cant = reading?.agents.filter(({ can_read }) => can_read === "no");
  const can = reading?.agents
    .filter(({ can_read }) => can_read !== "no")
    .map((each) => ({ name: nameOf(each), place: each.place }));
  const isOn = agent_reading === "on";
  return (
    <Toggle
      name={LET_READ}
      note={
        reading && (
          <>
            {whatItMeans(reading.places)}
            {can && can.length > 0 && (
              <span className="reading-who">{whoReads(can)}</span>
            )}
            {cant?.map((each) => (
              <span key={each.agent_id} className="reading-cant">
                {whyNot(nameOf(each), each)}
              </span>
            ))}
          </>
        )
      }
      end={<Training text={training} />}
      on={isOn}
      // Nobody says yes before they could see who gets it, and what for. A no is
      // always possible.
      disabled={disabled || (training === undefined && !isOn)}
      aria-describedby={training ? TRAINING_ID : undefined}
      save={(on) => setAgentReading(id, on)}
    />
  );
}

export const TRAINING_ID = "may-train";

/** Below the row of a switch. A link has no place in the label of one. */
export const Training = ({ text }: { text: string | null | undefined }) =>
  text ? (
    <p id={TRAINING_ID} className="note may-train">
      <MayTrain text={text} />
    </p>
  ) : null;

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
  const training = useMayTrain(places);
  return (
    <div className="row toggle">
      <label>
        <input
          type="checkbox"
          checked={value}
          disabled={training === undefined}
          aria-describedby={training ? TRAINING_ID : undefined}
          onChange={({ target }) => onChoose(target.checked)}
        />
        <About name={LET_READ} note={whatItMeans(places)} />
      </label>
      <Training text={training} />
    </div>
  );
}

/** Beside a task or a question that an agent wrote after files were read. */
export const AfterReading = ({ goesOn = false }: { goesOn?: boolean }) => (
  <span title={WHY_THAT_MATTERS}>
    {goesOn ? ", written after reading files" : AFTER_READING}
  </span>
);
