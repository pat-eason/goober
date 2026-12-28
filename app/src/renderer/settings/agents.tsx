// The agents: who there is, and everything about the one that is open.

import type { ChatChannel } from "@goober/protocol";
import { useEffect, useState } from "react";
import { Avatar, ChannelMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import {
  type AgentEntry,
  loadAgent,
  purgePersona,
  setAgentArchived,
  setChannelAgents,
  updateAgent,
  useAll,
  useOne,
} from "../nav/data/workspace.ts";
import { AGENTS, MODEL, placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { BackLink, useWayBack } from "../nav/way-back.tsx";
import { HowItPays, PlanPays } from "../providers/agent.tsx";
import { type KnownModels, modelName } from "../providers/model-names.ts";
import { useKnownModels } from "../providers/offer.ts";
import { CantReadCard } from "../reading/agent.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { PlanDocumentsSwitch } from "../workarea/plan/documents/switch.tsx";
import { AgentModel } from "./agent-model.tsx";
import { unlessTaken } from "./handle.ts";
import { useKey } from "./keys.tsx";
import { NEW, NewAgent } from "./new-agent.tsx";
import { ArchiveRow } from "./parts/archive-row.tsx";
import { DeleteText, OUT_OF_REACH } from "./parts/delete-text.tsx";
import {
  About,
  ButtonLink,
  Empty,
  Page,
  PlusIcon,
  Problem,
  Section,
} from "./parts/parts.tsx";
import { SavedText, Toggle } from "./parts/saved.tsx";
import { PriceCard } from "./price.tsx";
import { isPlan, LITELLM, providerName } from "./providers.ts";
import "./settings.css";

type AgentMap = ReadonlyMap<string, AgentEntry>;

function AgentsScreen({ rest }: { rest: readonly string[] }) {
  return (
    <>
      <Slot name="crumbs">Agents</Slot>
      <Ready>
        <Agents rest={rest} />
      </Ready>
    </>
  );
}

function Agents({ rest }: { rest: readonly string[] }) {
  const [chosen] = rest;
  const agents = useAll("agents");
  const known = useKnownModels();
  const all = [...agents.values()];
  // Someone has to be open, and the first one is as good as any. The address
  // says who, so it is still the same one when the list changes.
  const open = chosen ?? (all.find(({ archived }) => !archived) ?? all[0])?.id;
  useEffect(() => {
    if (chosen === undefined && open !== undefined)
      location.replace(placeOf.agent(open));
  }, [chosen, open]);
  if (open === undefined)
    return (
      <Page title="Agents" lead="They answer in your sessions.">
        <Empty>
          <p>
            There are no agents yet. Each one has a name, a model and a
            personality of its own.
          </p>
          <ButtonLink weight="main" href={placeOf.newAgent}>
            New agent
          </ButtonLink>
        </Empty>
      </Page>
    );
  const item = (agent: AgentEntry) => (
    <AgentItem
      key={agent.id}
      agent={agent}
      known={known}
      place={all.indexOf(agent)}
      open={agent.id === open}
    />
  );
  const archived = all.filter((agent) => agent.archived);
  return (
    <div
      className="agents"
      data-new={open === NEW || undefined}
      data-first={all.length === 0 || undefined}
    >
      {/* With nobody to choose from it would only lead to the form that is
          open, and lose where the user came from. */}
      {all.length > 0 && (
        <nav className="agent-list" aria-label="Agents">
          {all.filter((agent) => !agent.archived).map(item)}
          <ButtonLink weight="quiet" href={placeOf.newAgent}>
            <PlusIcon />
            New agent
          </ButtonLink>
          {archived.length > 0 && (
            <>
              <h2>Archived</h2>
              {archived.map(item)}
            </>
          )}
        </nav>
      )}
      {open === NEW ? (
        <NewAgent key={rest.join("/")} agents={agents} from={rest.slice(1)} />
      ) : (
        <AgentPage
          key={open}
          id={open}
          agents={agents}
          changing={rest[1] === MODEL}
          from={rest.slice(rest[1] === MODEL ? 2 : 1)}
        />
      )}
    </div>
  );
}

function AgentItem({
  agent,
  known,
  place,
  open,
}: {
  agent: AgentEntry;
  known: KnownModels | undefined;
  place: number;
  open: boolean;
}) {
  return (
    <a
      className="agent-item"
      href={placeOf.agent(agent.id)}
      aria-current={open ? "page" : undefined}
    >
      <Avatar name={written(agent.name)} place={place} />
      <About
        name={<Name of={agent.name} />}
        note={`@${written(agent.handle)}, ${modelName(known, agent.provider, agent.model)}`}
      />
    </a>
  );
}

function AgentPage({
  id,
  agents,
  changing,
  from,
}: {
  id: string;
  agents: AgentMap;
  /** The list of models is open. */
  changing: boolean;
  /** Where the user was sent here from: see way-back.tsx. */
  from: readonly string[];
}) {
  const way = useWayBack(from);
  const agent = useOne("agents", id);
  const missing = agent !== undefined && agent.persona === undefined;
  useEffect(() => {
    if (missing) loadAgent(id);
  }, [id, missing]);
  // Whoever has just emptied the field can still delete what was in it.
  const [had, setHad] = useState(false);
  if (!had && written(agent?.persona) !== "") setHad(true);
  if (agent === undefined)
    return (
      <Page title="No such agent">
        <Empty>
          <p>Nobody has this address.</p>
        </Empty>
      </Page>
    );
  const { name, handle, persona, archived } = agent;
  return (
    <Page
      title={<Name of={name} />}
      lead={archived ? "Archived. It doesn't answer." : undefined}
      before={<BackLink way={way} />}
    >
      <div className="two">
        <SavedText
          label="Name"
          value={written(name)}
          save={(name) => updateAgent({ id, name })}
        />
        <SavedText
          label="Handle"
          note={`Type @${written(handle)} to bring them in.`}
          value={written(handle)}
          save={(handle) =>
            unlessTaken(agents, handle, () => updateAgent({ id, handle }))
          }
        />
      </div>
      {/* One subject: the model, where it comes from, and what it costs. */}
      <div className="joined">
        <AgentModel agent={agent} changing={changing} from={from} />
        {isPlan(agent.provider) ? (
          <PlanPays
            name={plainName(name)}
            plan={agent.provider}
            back={[AGENTS, id, ...from]}
          />
        ) : agent.provider === LITELLM ? (
          <HowItPays name={plainName(name)} model={agent.model} />
        ) : (
          <>
            <KeyCard place={[AGENTS, id, ...from]} provider={agent.provider} />
            <PriceCard
              key={`${agent.provider}/${agent.model}`}
              provider={agent.provider}
              model={agent.model}
            />
          </>
        )}
        {/* On a plan the card about that says it. */}
        {!isPlan(agent.provider) && (
          <CantReadCard id={id} name={plainName(name)} />
        )}
      </div>
      <PlanDocumentsSwitch of={agent} />
      <div className="stack">
        <SavedText
          label="Personality"
          lines={5}
          placeholder="How this agent thinks, what it pushes back on, how it talks"
          disabled={persona === undefined}
          value={written(persona)}
          {...(persona === "purged"
            ? {
                note: (
                  <span className="purged">
                    The personality was deleted for good. The agent works
                    without one.
                  </span>
                ),
              }
            : {})}
          save={(persona) => updateAgent({ id, persona })}
        />
        {had && (
          <DeleteText
            label="Delete the personality"
            title={`Delete the personality of ${plainName(name)}?`}
            action="Delete it for good"
            purge={() => purgePersona(id)}
          >
            <p>The text goes, with every earlier version of it.</p>
            <p>
              The agent stays, with its name, handle and model, and everything
              it said. It works without a personality until you write another.
            </p>
            <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
          </DeleteText>
        )}
      </div>
      <Channels agent={id} archived={archived} />
      <ArchiveRow
        archived={archived}
        what="agent"
        name={plainName(name)}
        note="It stops answering and joins nothing new. What it said stays."
        archivedNote="It can answer again, and joins new sessions of its channels."
        set={(archived) => setAgentArchived(id, archived)}
      />
    </Page>
  );
}

function KeyCard({
  place,
  provider,
}: {
  /** This page, for the way back to it. */
  place: readonly string[];
  provider: string;
}) {
  const { answer } = useKey(provider);
  const name = providerName(provider);
  if (answer.state === "asking") return null;
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  return (
    <div className="card">
      <span>
        {answer.value
          ? `Your ${name} key is in the Mac Keychain`
          : `Goober has no ${name} key yet, so this agent can't answer`}
      </span>
      <ButtonLink href={placeOf.addKey(provider, place)}>
        {answer.value ? "Models and keys" : "Add key"}
      </ButtonLink>
    </div>
  );
}

function Channels({ agent, archived }: { agent: string; archived: boolean }) {
  const channels = [...useAll("channels").values()].filter(
    ({ archived }) => !archived,
  );
  return (
    <Section title="Channels">
      {channels.length === 0 && (
        <Empty>
          <p>There are no channels yet.</p>
          <ButtonLink href={placeOf.newChannel}>New channel</ButtonLink>
        </Empty>
      )}
      <div className="rows">
        {channels.map((channel) => (
          <Membership
            key={channel.id}
            channel={channel}
            agent={agent}
            archived={archived}
          />
        ))}
      </div>
    </Section>
  );
}

function Membership({
  channel: { id, name, color, icon, agents, lead },
  agent,
  archived,
}: {
  channel: ChatChannel;
  agent: string;
  archived: boolean;
}) {
  const member = agents.includes(agent);
  return (
    <Toggle
      before={<ChannelMark color={color} icon={icon} />}
      name={<Name of={name} />}
      on={member}
      // An archived one can only leave.
      disabled={archived && !member}
      save={(join) =>
        setChannelAgents(id, ...withAgent(agents, lead, agent, join))
      }
      end={
        <span className="note">
          {lead === agent
            ? "Answers when nobody is mentioned"
            : member
              ? "Answers when mentioned"
              : "Not in this channel"}
        </span>
      }
    />
  );
}

export const agents: Screen = {
  id: AGENTS,
  label: "Agents",
  icon: (
    <Icon>
      <circle cx="6" cy="5.500" r="2.300" />
      <path d="M1.800 13c.4-2.400 2-3.600 4.200-3.600s3.800 1.200 4.200 3.600M10.500 3.400a2.200 2.200 0 0 1 0 4.200M12 9.800c1.300.5 2 1.600 2.200 3.200" />
    </Icon>
  ),
  place: "start",
  Component: AgentsScreen,
};
