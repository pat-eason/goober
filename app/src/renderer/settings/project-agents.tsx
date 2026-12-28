// Who a new session of a project starts with: the agents of its channel, and
// after them those that are in this project only.

import { LIMITS, type Project } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { Avatar } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import {
  type AgentEntry,
  addProjectAgent,
  removeProjectAgent,
  useAll,
  useOne,
} from "../nav/data/workspace.ts";
import { PROJECTS, placeOf } from "../nav/places.ts";
import { GoesToPlan } from "../providers/goes-to-plan.tsx";
import { type KnownModels, modelName } from "../providers/model-names.ts";
import { useKnownModels } from "../providers/offer.ts";
import { toast } from "./parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Choice,
  PlusIcon,
  Problem,
  Row,
  Section,
  useAction,
} from "./parts/parts.tsx";
import { UNCHANGED } from "./parts/saved.tsx";

const list = new Intl.ListFormat("en");

export function ProjectAgents({ project }: { project: Project }) {
  const { id, name, channel_id, agents: own, state } = project;
  const channel = useOne("channels", channel_id);
  const agents = useAll("agents");
  const known = useKnownModels();
  const everybody = [...agents.values()];
  const [adding, setAdding] = useState(false);
  const end = useRef<HTMLDivElement>(null);
  /** How often a row or the form went away at the click of a button in it. */
  const [gone, setGone] = useState(0);
  useEffect(() => {
    // The button had the focus. Unless the user is somewhere else by now, go on
    // with the first thing after the rows.
    if (gone > 0 && document.activeElement === document.body)
      end.current?.querySelector<HTMLElement>("select, button, a")?.focus();
  }, [gone]);

  const shared = channel?.agents ?? [];
  const there = (id: string) => agents.get(id)?.archived === false;
  const names = shared
    .filter(there)
    .map((id) => plainName(agents.get(id)?.name));
  // Who is in a channel without a name can't be changed any more.
  const ended = channel?.name === "purged";
  const from = ended ? "the channel" : plainName(channel?.name);
  const open = state === "open";
  // Each of them once, and those of the channel first, as the engine does it.
  const joining = new Set([...shared, ...own].filter(there)).size;
  const others = everybody.filter(
    (agent) =>
      !agent.archived && !shared.includes(agent.id) && !own.includes(agent.id),
  );
  const wentAway = () => setGone((times) => times + 1);

  return (
    <Section
      title="Agents"
      note={`${
        names.length === 0
          ? `There is nobody in ${from} right now.`
          : `${list.format(names)} ${names.length === 1 ? "comes" : "come"} from ${from}.`
      }${open ? ` Add someone just for this project${ended ? "" : ", or change who's in the channel"}.` : ""}`}
    >
      {own.length > 0 && (
        <div className="rows" data-own-agents>
          {own.map((agent) => (
            <Own
              key={agent}
              project={id}
              projectName={plainName(name)}
              agent={agents.get(agent)}
              known={known}
              place={everybody.findIndex(({ id }) => id === agent)}
              shared={shared.includes(agent) ? from : undefined}
              editable={open}
              removed={wentAway}
            />
          ))}
        </div>
      )}
      {names.length === 0 && !own.some(there) && (
        <p className="soft">Nobody would answer in a new session here.</p>
      )}
      {joining > LIMITS.agents && (
        <p className="soft">
          A session starts with {LIMITS.agents} agents at most, so the last{" "}
          {joining - LIMITS.agents} of these don't join new ones.
        </p>
      )}
      <div ref={end}>
        {adding && open ? (
          <AddAgent
            project={id}
            others={others}
            alone={everybody.filter((it) => !it.archived).length < 2}
            close={() => {
              setAdding(false);
              wentAway();
            }}
          />
        ) : (
          <div className="buttons">
            {open && own.length < LIMITS.agents && (
              <Button onClick={() => setAdding(true)}>
                <PlusIcon />
                Add agent
              </Button>
            )}
            {!ended && (
              <ButtonLink weight="quiet" href={placeOf.channel(channel_id)}>
                Channel settings
              </ButtonLink>
            )}
          </div>
        )}
      </div>
      {open && own.length >= LIMITS.agents && (
        <p className="soft">
          A project can have {LIMITS.agents} agents of its own, and this one
          does.
        </p>
      )}
    </Section>
  );
}

function Own({
  project,
  projectName,
  agent,
  known,
  place,
  shared,
  editable,
  removed,
}: {
  project: string;
  projectName: string;
  agent: AgentEntry | undefined;
  known: KnownModels | undefined;
  place: number;
  /** The name of the channel, if the agent is in that as well. */
  shared: string | undefined;
  editable: boolean;
  removed: () => void;
}) {
  const { busy, problem, run } = useAction(UNCHANGED);
  if (agent === undefined) return null;
  const { id, name, provider, model, archived } = agent;
  const remove = async () => {
    const said = `${plainName(name)} isn't in ${projectName} any more.`;
    const back = await removeProjectAgent(project, id);
    toast({ text: said, undo: back });
    removed();
  };
  return (
    <Row
      end={
        editable ? (
          <Button
            weight="quiet"
            busy={busy}
            aria-label={`Remove ${written(name)} from this project`}
            onClick={() => void run(remove)}
          >
            Remove
          </Button>
        ) : undefined
      }
    >
      <span className="member">
        <Avatar name={written(name)} place={place} />
        <About
          name={
            <>
              <Name of={name} />{" "}
              <span className="model">{modelName(known, provider, model)}</span>
            </>
          }
          note={
            archived
              ? "Only in this project. Archived, so it joins nothing new."
              : shared === undefined
                ? "Only in this project"
                : `In this project, and also in ${shared}`
          }
        />
      </span>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Row>
  );
}

function AddAgent({
  project,
  others,
  alone,
  close,
}: {
  project: string;
  others: readonly AgentEntry[];
  /** There is at most one agent at all. */
  alone: boolean;
  close: () => void;
}) {
  const [chosen, setChosen] = useState<string>();
  const { busy, problem, run } = useAction("Not added.");
  const form = useRef<HTMLFormElement>(null);
  // The form comes after a click on "Add agent", so this is next.
  const make = useRef<HTMLAnchorElement>(null);
  useEffect(
    () => (form.current?.querySelector("select") ?? make.current)?.focus(),
    [],
  );
  const agent = others.find(({ id }) => id === chosen) ?? others[0];
  // It joins this project, and the way back leads here.
  const newAgent = placeOf.newAgentFor([
    PROJECTS,
    "project",
    project,
    "settings",
  ]);
  if (agent === undefined)
    return (
      <div className="stack">
        <p className="soft">
          {alone
            ? "There is no other agent yet."
            : "Every agent takes part here already."}{" "}
          A new one joins this project.
        </p>
        <div className="buttons">
          <ButtonLink href={newAgent} ref={make}>
            New agent
          </ButtonLink>
          <Button weight="quiet" onClick={close}>
            Cancel
          </Button>
        </div>
      </div>
    );
  return (
    <form
      ref={form}
      className="stack"
      onSubmit={async (event) => {
        event.preventDefault();
        if (await run(() => addProjectAgent(project, agent.id))) close();
      }}
    >
      <Choice
        label="Who joins this project"
        value={agent.id}
        options={others.map(({ id, name, handle }) => [
          id,
          `${plainName(name)}, @${written(handle)}`,
        ])}
        onChoose={setChosen}
        problem={problem}
      />
      <GoesToPlan
        who={{
          names: [plainName(agent.name)],
          ids: [agent.id],
          provider: agent.provider,
        }}
        where={{ project }}
        // It takes part in new sessions, where nothing was said yet.
        wasSaid={false}
      />
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          Add
        </Button>
        <ButtonLink href={newAgent}>New agent</ButtonLink>
        <Button weight="quiet" onClick={close}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
