// The agents: who there is, and everything about the one that is open.

import type { ChatChannel } from "@goober/protocol";
import { useEffect, useState } from "react";
import { Avatar, ChannelMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import { hasCode, Refusal } from "../nav/data/problems.ts";
import {
  type AgentEntry,
  createAgent,
  loadAgent,
  purgePersona,
  setAgentArchived,
  setChannelAgents,
  updateAgent,
  useAll,
  useOne,
} from "../nav/data/workspace.ts";
import { AGENTS, goTo, placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { HowItPays, PickModel, SavedModel } from "../providers/agent.tsx";
import {
  nameWithPlace,
  usePlace,
  useProviderOptions,
} from "../providers/data.ts";
import { Icon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { useKey } from "./keys.tsx";
import { ArchiveRow } from "./parts/archive-row.tsx";
import { DeleteText, OUT_OF_REACH } from "./parts/delete-text.tsx";
import { CreateForm } from "./parts/form.tsx";
import {
  About,
  ButtonLink,
  Choice,
  Empty,
  Page,
  PlusIcon,
  Problem,
  Section,
  TextField,
} from "./parts/parts.tsx";
import { SavedChoice, SavedText, Toggle } from "./parts/saved.tsx";
import { PriceCard } from "./price.tsx";
import { LITELLM, type Provider, providerName } from "./providers.ts";
import "./settings.css";

const NEW = "new";

type AgentMap = ReadonlyMap<string, AgentEntry>;

function AgentsScreen({ rest }: { rest: readonly string[] }) {
  return (
    <>
      <Slot name="crumbs">Agents</Slot>
      <Ready>
        <Agents chosen={rest[0]} />
      </Ready>
    </>
  );
}

function Agents({ chosen }: { chosen: string | undefined }) {
  const agents = useAll("agents");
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
      place={all.indexOf(agent)}
      open={agent.id === open}
    />
  );
  const archived = all.filter((agent) => agent.archived);
  return (
    <div className="agents">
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
      {open === NEW ? (
        <NewAgent agents={agents} />
      ) : (
        <AgentPage key={open} id={open} agents={agents} />
      )}
    </div>
  );
}

function AgentItem({
  agent,
  place,
  open,
}: {
  agent: AgentEntry;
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
        note={`@${written(agent.handle)}, ${agent.model}`}
      />
    </a>
  );
}

/** Say who has a handle. Archived agents keep theirs, so it can be a surprise. */
async function unlessTaken<T>(
  agents: AgentMap,
  handle: string,
  job: () => Promise<T>,
): Promise<T> {
  try {
    return await job();
  } catch (error) {
    if (!hasCode(error, "handle_taken")) throw error;
    const taken = handle.toLowerCase();
    const owner = [...agents.values()].find(
      (agent) => written(agent.handle).toLowerCase() === taken,
    );
    if (owner === undefined) throw error;
    const who = plainName(owner.name);
    throw new Refusal(
      owner.archived
        ? `${who} is archived and keeps @${handle}, so that old conversations stay clear. Pick another.`
        : `${who} already uses @${handle}. Pick another.`,
      "handle",
    );
  }
}

const PROVIDER_LABEL = "Where its model comes from";
const MODEL_NOTE = "The provider's own id of the model.";

function NewAgent({ agents }: { agents: AgentMap }) {
  const [name, setName] = useState("");
  const [handle, setHandle] = useState("");
  const [provider, setProvider] = useState<Provider>("anthropic");
  const [model, setModel] = useState("");
  const [persona, setPersona] = useState("");
  const providerOptions = useProviderOptions();
  const create = () =>
    unlessTaken(agents, handle, async () => {
      const params = { name, handle, provider, model: model.trim(), persona };
      goTo(placeOf.agent(await createAgent(params)));
    });
  return (
    <Page title="New agent">
      <CreateForm
        action="Add agent"
        create={create}
        fields={(problem) => (
          <>
            <div className="two">
              <TextField
                label="Name"
                value={name}
                onText={setName}
                problem={problem("name")}
              />
              <TextField
                label="Handle"
                note="Type @ and the handle in a session to bring them in."
                value={handle}
                onText={setHandle}
                problem={problem("handle")}
              />
              <Choice
                label={PROVIDER_LABEL}
                value={provider}
                options={providerOptions}
                onChoose={(next) => {
                  setProvider(next);
                  // An id of one means nothing to the other.
                  if ([provider, next].includes(LITELLM)) setModel("");
                }}
                problem={problem("provider")}
              />
              {provider === LITELLM ? (
                <PickModel
                  value={model}
                  onChoose={setModel}
                  problem={problem("model")}
                />
              ) : (
                <TextField
                  label="Model"
                  note={MODEL_NOTE}
                  value={model}
                  onText={setModel}
                  problem={problem("model")}
                />
              )}
            </div>
            <TextField
              label="Personality"
              lines={5}
              placeholder="How this agent thinks, what it pushes back on, how it talks"
              value={persona}
              onText={setPersona}
              problem={problem("persona")}
            />
          </>
        )}
      />
    </Page>
  );
}

function AgentPage({ id, agents }: { id: string; agents: AgentMap }) {
  const agent = useOne("agents", id);
  const missing = agent !== undefined && agent.persona === undefined;
  useEffect(() => {
    if (missing) loadAgent(id);
  }, [id, missing]);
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
        <Model agent={agent} />
      </div>
      {agent.provider === LITELLM ? (
        <HowItPays name={plainName(name)} model={agent.model} />
      ) : (
        <>
          <KeyCard provider={agent.provider} />
          <PriceCard
            key={`${agent.provider}/${agent.model}`}
            provider={agent.provider}
            model={agent.model}
          />
        </>
      )}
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
        <DeleteText
          label="Delete the personality"
          title={`Delete the personality of ${plainName(name)}?`}
          action="Delete it for good"
          purge={() => purgePersona(id)}
        >
          <p>The text goes, with every earlier version of it.</p>
          <p>
            The agent stays, with its name, handle and model, and everything it
            said. It works without a personality until you write another.
          </p>
          <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
        </DeleteText>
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

/**
 * The provider and its model. An id of one provider means nothing to another,
 * so a new provider is only saved together with a model.
 */
function Model({ agent: { id, provider, model } }: { agent: AgentEntry }) {
  const [next, setNext] = useState<Provider>();
  const place = usePlace();
  const options = useProviderOptions();
  const value = next === undefined ? model : "";
  const save = async (text: string) => {
    const model = text.trim();
    await updateAgent({ id, ...(next && { provider: next }), model });
    setNext(undefined);
  };
  return (
    <>
      <SavedChoice
        label={PROVIDER_LABEL}
        value={next ?? (provider as Provider)}
        options={options}
        save={async (chosen) =>
          setNext(chosen === provider ? undefined : chosen)
        }
      />
      {(next ?? provider) === LITELLM ? (
        <SavedModel
          key={next}
          value={value}
          save={save}
          note={
            next &&
            `Pick a model of ${nameWithPlace(next, place)}. Until then nothing changes.`
          }
        />
      ) : (
        <SavedText
          key={next}
          label="Model"
          note={
            next === undefined
              ? MODEL_NOTE
              : `Enter a model of ${providerName(next)}. Until then nothing changes.`
          }
          value={value}
          save={save}
        />
      )}
    </>
  );
}

function KeyCard({ provider }: { provider: string }) {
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
      <ButtonLink href={placeOf.keys}>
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
