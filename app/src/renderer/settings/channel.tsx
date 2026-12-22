// Everything about one channel.

import type { ChatChannel, Project } from "@goober/protocol";
import { Avatar, ChannelMark, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { IdentityPicker } from "../identifiers/picker.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import {
  type AgentEntry,
  purgeChannel,
  setChannelAgents,
  setChannelArchived,
  setLook,
  updateChannel,
  useAll,
} from "../nav/data/workspace.ts";
import { ProjectRow } from "../nav/everything.tsx";
import { PROJECTS, placeOf } from "../nav/places.ts";
import { useKnownModels } from "../providers/model-list.tsx";
import { modelName } from "../providers/model-names.ts";
import { ArchiveRow } from "./parts/archive-row.tsx";
import {
  ButtonLink,
  Page,
  PlusIcon,
  Problem,
  Section,
  useSaving,
} from "./parts/parts.tsx";
import { PurgeRow } from "./parts/purge-row.tsx";
import { SavedText, Toggle, UNCHANGED } from "./parts/saved.tsx";

export function ChannelSettings({ channel }: { channel: ChatChannel }) {
  const { id, name, purpose, color, icon, archived } = channel;
  const projects = [...useAll("projects").values()].filter(
    ({ channel_id }) => channel_id === id,
  );
  const look = useSaving(UNCHANGED);
  const open = projects.filter(({ state }) => state === "open");
  const [first] = open;
  // Without a name it can't be used any more, so there is nothing to change.
  const purged = name === "purged";
  return (
    <Page
      mark={<ChannelMark color={color} icon={icon} size="page" />}
      title={<Name of={name} />}
      lead={
        purged
          ? "Channel settings. Its name was deleted for good, so it can't come back."
          : archived
            ? "Channel settings. It is archived, and hidden with its projects."
            : "Channel settings"
      }
    >
      {!purged && (
        <>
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
          <Members channel={channel} />
        </>
      )}
      <Section
        title="Projects"
        note={
          purged && projects.length > 0
            ? "They stay as they are. Each can move to another channel, in its settings."
            : undefined
        }
      >
        {projects.length === 0 ? (
          <p className="soft">
            {purged
              ? "There are none in this channel."
              : "There are none in this channel yet."}
          </p>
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
      {!purged && (
        <Section title="Color and icon">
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
        </Section>
      )}
      <div>
        {!purged && (
          <ArchiveRow
            archived={archived}
            what="channel"
            name={plainName(name)}
            note="Hides it and its projects from the sidebar. Workspaces and sessions stay as they are."
            archivedNote="Shows it and its projects in the sidebar again."
            set={(archived) => setChannelArchived(id, archived)}
          />
        )}
        {archived && <Purge channel={channel} open={open} />}
      </div>
    </Page>
  );
}

const list = new Intl.ListFormat("en");

/** Which projects are in the way, by name as long as there are few. */
function inTheWay(open: readonly Project[]): string {
  const said =
    open.length > 3
      ? `${open.length} projects in this channel`
      : list.format(open.map(({ name }) => plainName(name)));
  return open.length === 1
    ? `${said} is still open. Close it first, or move it to another channel.`
    : `${said} are still open. Close them first, or move them to another channel.`;
}

/** Deletes what the channel is called. Its projects stay. */
function Purge({
  channel: { id, name },
  open,
}: {
  channel: ChatChannel;
  /** They have to go before it can be done. */
  open: readonly Project[];
}) {
  return (
    <PurgeRow
      purged={name === "purged"}
      row={{
        name: "Delete its name from Goober",
        note: "For good. Its projects and what was said in them stay.",
      }}
      done={{
        name: "The name of this channel was deleted",
        note: "Its projects and what was said in them stay.",
        said: "The name and purpose are deleted for good.",
        kept: "Goober kept what is in the channel's projects:",
        repeats: "Any of it can repeat the channel's name.",
      }}
      blocked={open.length > 0 ? inTheWay(open) : undefined}
      title={`Delete the name of ${plainName(name)}?`}
      action="Delete it for good"
      purge={async () => {
        const { kept, ...result } = await purgeChannel(id);
        return { ...result, remains: kept };
      }}
    >
      <p>
        What goes: the channel's name, what it's for, and every earlier version
        of these. The channel can't be used or brought back any more.
      </p>
      <p>
        What stays: the projects in it with their own names, and their sessions
        with messages and titles. Those can repeat the channel's name.
      </p>
    </PurgeRow>
  );
}

/** Who takes part, and who answers when nobody is mentioned. */
function Members({
  channel: { id, agents: members, lead, archived },
}: {
  channel: ChatChannel;
}) {
  const agents = [...useAll("agents").values()];
  const known = useKnownModels();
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
        <p className="soft">There are no agents yet.</p>
      ) : (
        <div className="rows">
          {shown.map((agent) => (
            <Member
              key={agent.id}
              agent={agent}
              model={modelName(known, agent.provider, agent.model)}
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
      {!archived && (
        <div className="buttons">
          <ButtonLink href={placeOf.newAgentFor([PROJECTS, "channel", id])}>
            <PlusIcon />
            New agent
          </ButtonLink>
        </div>
      )}
    </Section>
  );
}

function Member({
  agent: { name, archived },
  model,
  place,
  member,
  lead,
  join,
  makeLead,
}: {
  agent: AgentEntry;
  /** What it is called. */
  model: string;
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
