// All channels with all their projects. It is the way around in a window without
// room for a sidebar, and the only place that also has what was put away.

import type { ChatChannel, Project } from "@goober/protocol";
import { ChannelMark, ProjectMark } from "../identifiers/marks.tsx";
import { Name } from "../identifiers/names.tsx";
import {
  About,
  ButtonLink,
  Empty,
  GoIcon,
  Page,
  PlusIcon,
  Section,
} from "../settings/parts/parts.tsx";
import { useAll } from "./data/workspace.ts";
import { placeOf } from "./places.ts";
import { Trail } from "./trail.tsx";

export function Everything() {
  const channels = [...useAll("channels").values()];
  const projects = [...useAll("projects").values()];
  const listed = channels.filter(({ archived }) => !archived);
  const archived = channels.filter(({ archived }) => archived);
  const block = (channel: ChatChannel) => (
    <Channel
      key={channel.id}
      channel={channel}
      projects={projects.filter(({ channel_id }) => channel_id === channel.id)}
    />
  );
  return (
    <>
      <Trail parts={[{ name: "Projects" }]} />
      <Page
        title="Projects"
        lead="A channel holds projects, and the agents who work on them."
        end={
          <div className="buttons">
            <ButtonLink href={placeOf.newChannel}>
              <PlusIcon />
              New channel
            </ButtonLink>
            <ButtonLink href={placeOf.newProject()}>
              <PlusIcon />
              New project
            </ButtonLink>
          </div>
        }
      >
        {channels.length === 0 && (
          <Empty>
            <p>
              There is nothing here yet. Start with a project. It makes the
              first channel too.
            </p>
          </Empty>
        )}
        {listed.length > 0 && (
          <div className="everything">{listed.map(block)}</div>
        )}
        {archived.length > 0 && (
          <Section
            title="Archived"
            note={
              archived.every(({ name }) => name === "purged")
                ? "Hidden from the sidebar, with their projects. A channel whose name was deleted can't come back."
                : "Hidden from the sidebar, with their projects. Open one to bring it back."
            }
          >
            <div className="everything">{archived.map(block)}</div>
          </Section>
        )}
      </Page>
    </>
  );
}

function Channel({
  channel,
  projects,
}: {
  channel: ChatChannel;
  projects: readonly Project[];
}) {
  return (
    <div>
      <a className="row channel-row" href={placeOf.channel(channel.id)}>
        <ChannelMark color={channel.color} icon={channel.icon} />
        <Name of={channel.name} />
        <GoIcon />
      </a>
      <div className="within">
        {projects.map((project) => (
          <ProjectRow key={project.id} project={project} />
        ))}
      </div>
    </div>
  );
}

/** Leads to its page, which has all its sessions, and says how many there are. */
export function ProjectRow({ project }: { project: Project }) {
  const sessions = useAll("sessions");
  let count = 0;
  for (const { project_id } of sessions.values())
    if (project_id === project.id) count++;
  const said = `${count} ${count === 1 ? "session" : "sessions"}`;
  return (
    <a className="row" href={placeOf.projectPage(project.id)}>
      <ProjectMark color={project.color} icon={project.icon} />
      <About name={<Name of={project.name} />} />
      <span className="note">
        {project.state === "closed" ? `Closed, ${said}` : said}
      </span>
      <GoIcon />
    </a>
  );
}
