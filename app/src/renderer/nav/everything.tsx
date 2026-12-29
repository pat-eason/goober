// The work in every project, by channel in the order of the sidebar. It is the way
// around in a window without room for a sidebar, and the only place that also has
// what was put away.

import type { ChatChannel, Project } from "@goober/protocol";
import type { ReactNode } from "react";
import { WhatIs } from "../guide/link.tsx";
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
import { askedOf, useWork } from "../work/lines.ts";
import { WorkLine, WorkList } from "../work/list.tsx";
import { NewWork } from "../work/new-work.tsx";
import { withoutGitHub } from "../work/words.ts";
import { useAll } from "./data/workspace.ts";
import { placeOf } from "./places.ts";
import { Trail } from "./trail.tsx";

export function Everything() {
  const channels = [...useAll("channels").values()];
  const projects = [...useAll("projects").values()];
  const { lineOf, now, isKnown } = useWork();
  const listed = channels.filter(({ archived }) => !archived);
  const archived = channels.filter(({ archived }) => archived);
  const isIn = (all: readonly ChatChannel[], { channel_id }: Project) =>
    all.some(({ id }) => id === channel_id);
  const closed = projects.filter(
    (project) => project.state === "closed" && isIn(listed, project),
  );
  const groups = listed.map((channel) => ({
    channel,
    lines: projects
      .filter(
        ({ channel_id, state }) =>
          channel_id === channel.id && state !== "closed",
      )
      .map(lineOf),
  }));
  const lines = groups.flatMap((group) => group.lines);
  const asked = askedOf(lines);
  const off = lines.filter(({ item }) => item?.pr_status_on === false).length;
  return (
    <>
      <Trail parts={[{ name: "Projects" }]} />
      <Page
        title="Projects"
        isWide
        end={
          <div className="buttons">
            <ButtonLink href={placeOf.newChannel}>
              <PlusIcon />
              New channel
            </ButtonLink>
            <NewWork />
          </div>
        }
      >
        {channels.length === 0 && (
          <Empty>
            <p>
              There is nothing here yet. Start with a project. It makes the
              first channel too.
            </p>
            <WhatIs idea="channel" />
          </Empty>
        )}
        {groups.length > 0 && (
          <div className="everything" aria-busy={!isKnown}>
            {groups.map(({ channel, lines }) => (
              <Channel key={channel.id} channel={channel}>
                {lines.length === 0 ? (
                  <p className="note">No open project</p>
                ) : (
                  <WorkList>
                    {lines.map((line) => (
                      <WorkLine
                        key={line.project.id}
                        line={line}
                        asks={asked.has(line.project.id)}
                        now={now}
                      />
                    ))}
                  </WorkList>
                )}
              </Channel>
            ))}
          </div>
        )}
        {off > 0 && <p className="note">{withoutGitHub(off)}</p>}
        {closed.length > 0 && (
          <Section title="Closed" note="Open one to go on with it.">
            <div>
              {closed.map((project) => (
                <ProjectRow key={project.id} project={project} />
              ))}
            </div>
          </Section>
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
            <div className="everything">
              {archived.map((channel) => (
                <Channel key={channel.id} channel={channel}>
                  {projects
                    .filter(({ channel_id }) => channel_id === channel.id)
                    .map((project) => (
                      <ProjectRow key={project.id} project={project} />
                    ))}
                </Channel>
              ))}
            </div>
          </Section>
        )}
      </Page>
    </>
  );
}

const Channel = ({
  channel,
  children,
}: {
  channel: ChatChannel;
  children: ReactNode;
}) => (
  <div>
    <a className="row channel-row" href={placeOf.channel(channel.id)}>
      <ChannelMark color={channel.color} icon={channel.icon} />
      <Name of={channel.name} />
      <GoIcon />
    </a>
    <div className="within">{children}</div>
  </div>
);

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
