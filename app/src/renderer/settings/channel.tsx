// Everything about one channel.

import type { ChatChannel } from "@goober/protocol";
import { Avatar, ChannelMark, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { IdentityPicker } from "../identifiers/picker.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import {
  type AgentEntry,
  setChannelAgents,
  setChannelArchived,
  setLook,
  updateChannel,
  useAll,
} from "../nav/data/workspace.ts";
import { ProjectRow } from "../nav/everything.tsx";
import { placeOf } from "../nav/places.ts";
import { ArchiveRow } from "./parts/archive-row.tsx";
import {
  ButtonLink,
  Empty,
  Page,
  PlusIcon,
  Problem,
  Section,
  useSaving,
} from "./parts/parts.tsx";
import { SavedText, Toggle, UNCHANGED } from "./parts/saved.tsx";

export function ChannelSettings({ channel }: { channel: ChatChannel }) {
  const { id, name, purpose, color, icon, archived } = channel;
  const projects = [...useAll("projects").values()].filter(
    ({ channel_id }) => channel_id === id,
  );
  const look = useSaving(UNCHANGED);
  const first = projects.find(({ state }) => state === "open");
  return (
    <Page
      mark={<ChannelMark color={color} icon={icon} size="page" />}
      title={<Name of={name} />}
      lead={
        archived
          ? "Channel settings. It is archived, and hidden with its projects."
          : "Channel settings"
      }
    >
      <div className="stack">
        <SavedText
          label="Name"
          value={written(name)}
          save={(name) => updateChannel({ id, name })}
        />
        <SavedText
          label="What it's for. Agents here read this."
          lines={3}
          value={written(purpose)}
          save={(purpose) => updateChannel({ id, purpose })}
        />
      </div>
      <div className="stack">
        <IdentityPicker
          color={color}
          icon={icon}
          choose={(change) =>
            void look.run(() => setLook("channels", { id, ...change }))
          }
        >
          <div className="marked marked-channel">
            <ChannelMark color={color} icon={icon} />
            <Name of={name} />
          </div>
          {first && (
            <div className="marked">
              <ProjectMark color={first.color} icon={first.icon} />
              <Name of={first.name} />
            </div>
          )}
        </IdentityPicker>
        {look.problem !== undefined && <Problem>{look.problem}</Problem>}
      </div>
      <Members channel={channel} />
      <Section title="Projects">
        {projects.length === 0 ? (
          <p className="soft">There are none in this channel yet.</p>
        ) : (
          <div>
            {projects.map((project) => (
              <ProjectRow key={project.id} project={project} />
            ))}
          </div>
        )}
        {!archived && (
          <div className="buttons">
            <ButtonLink href={placeOf.newProject(id)}>
              <PlusIcon />
              New project
            </ButtonLink>
          </div>
        )}
      </Section>
      <ArchiveRow
        archived={archived}
        what="channel"
        name={plainName(name)}
        note="Hides it and its projects from the sidebar. Workspaces and sessions stay as they are."
        archivedNote="Shows it and its projects in the sidebar again."
        set={(archived) => setChannelArchived(id, archived)}
      />
    </Page>
  );
}

/** Who takes part, and who answers when nobody is mentioned. */
function Members({
  channel: { id, agents: members, lead },
}: {
  channel: ChatChannel;
}) {
  const agents = [...useAll("agents").values()];
  const leading = useSaving(UNCHANGED);
  // An archived agent stays where it was, and cannot be added again.
  const shown = agents.filter(
    (agent) => !agent.archived || members.includes(agent.id),
  );
  const someone = agents.some(
    (agent) => !agent.archived && members.includes(agent.id),
  );
  return (
    <Section
      title="Agents"
      note="They join every new session here. One of them answers when you don't mention anyone."
    >
      {shown.length === 0 ? (
        <Empty>
          <p>There are no agents yet.</p>
          <ButtonLink href={placeOf.newAgent}>New agent</ButtonLink>
        </Empty>
      ) : (
        <div className="rows">
          {shown.map((agent) => (
            <Member
              key={agent.id}
              agent={agent}
              place={agents.indexOf(agent)}
              member={members.includes(agent.id)}
              lead={lead === agent.id}
              join={(join) =>
                setChannelAgents(
                  id,
                  ...withAgent(members, lead, agent.id, join),
                )
              }
              makeLead={() =>
                void leading.run(() => setChannelAgents(id, members, agent.id))
              }
            />
          ))}
        </div>
      )}
      {leading.problem !== undefined && <Problem>{leading.problem}</Problem>}
      {shown.length > 0 && !someone && (
        <p className="soft" role="status">
          Pick at least one agent, or sessions here will have nobody to answer.
        </p>
      )}
    </Section>
  );
}

function Member({
  agent: { name, model, archived },
  place,
  member,
  lead,
  join,
  makeLead,
}: {
  agent: AgentEntry;
  place: number;
  member: boolean;
  lead: boolean;
  join: (join: boolean) => Promise<void>;
  makeLead: () => void;
}) {
  return (
    <Toggle
      before={<Avatar name={written(name)} place={place} />}
      name={
        <>
          <Name of={name} />{" "}
          <span className="model">{archived ? "archived" : model}</span>
        </>
      }
      on={member}
      save={join}
      end={
        <label className="lead" data-out={!member || undefined}>
          <input
            type="radio"
            name="lead"
            checked={lead}
            disabled={!member}
            onChange={makeLead}
            aria-label={`${written(name)} answers by default`}
          />
          Answers by default
        </label>
      }
    />
  );
}
