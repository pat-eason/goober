// The screen for channels, projects and sessions. Each of them has a page, and
// without an address of one it shows all of them, also those that are archived
// or closed.

import { Name } from "../identifiers/names.tsx";
import { ChannelSettings } from "../settings/channel.tsx";
import { ButtonLink, Empty, Page } from "../settings/parts/parts.tsx";
import { ProjectSettings } from "../settings/project.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { useOne } from "./data/workspace.ts";
import { Everything } from "./everything.tsx";
import { NewChannel, NewProject, NewSession } from "./new.tsx";
import { PROJECTS, placeOf } from "./places.ts";
import { ProjectPage } from "./project.tsx";
import { Ready } from "./ready.tsx";
import { SessionPage } from "./session.tsx";
import { Trail } from "./trail.tsx";

function Projects({ rest }: { rest: readonly string[] }) {
  return (
    <Ready>
      <Place key={rest.join("/")} rest={rest} />
    </Ready>
  );
}

function Place({ rest: [kind, id = "", part] }: { rest: readonly string[] }) {
  switch (kind) {
    case undefined:
      return <Everything />;
    case "channel":
      return <OfChannel id={id} />;
    case "project":
      return <OfProject id={id} settings={part === "settings"} />;
    case "session":
      return <OfSession id={id} />;
    case "new-channel":
      return <NewChannel />;
    case "new-project":
      return <NewProject channel={id} />;
    case "new-session":
      return <NewSession project={id} />;
    default:
      return <Nothing what="page" />;
  }
}

const SETTINGS = { name: "Settings" };

function OfChannel({ id }: { id: string }) {
  const channel = useOne("channels", id);
  if (channel === undefined) return <Nothing what="channel" />;
  return (
    <>
      <Trail parts={[{ name: <Name of={channel.name} /> }, SETTINGS]} />
      <ChannelSettings channel={channel} />
    </>
  );
}

function OfProject({ id, settings }: { id: string; settings: boolean }) {
  const project = useOne("projects", id);
  const channel = useOne("channels", project?.channel_id ?? "");
  if (project === undefined) return <Nothing what="project" />;
  const trail = [
    {
      name: <Name of={channel?.name} />,
      href: placeOf.channel(project.channel_id),
    },
    { name: <Name of={project.name} />, href: placeOf.project(id) },
  ];
  return settings ? (
    <>
      <Trail parts={[...trail, SETTINGS]} />
      <ProjectSettings project={project} />
    </>
  ) : (
    <>
      <Trail parts={[trail[0] ?? SETTINGS, { name: trail[1]?.name }]} />
      <ProjectPage project={project} />
    </>
  );
}

function OfSession({ id }: { id: string }) {
  const session = useOne("sessions", id);
  const project = useOne("projects", session?.project_id ?? "");
  if (session === undefined || project === undefined)
    return <Nothing what="session" />;
  return (
    <>
      <Trail
        parts={[
          {
            name: <Name of={project.name} />,
            href: placeOf.project(project.id),
          },
          { name: <Name of={session.title} none="Untitled session" /> },
        ]}
      />
      <SessionPage session={session} project={project} />
    </>
  );
}

/** An old address, or one of something that was taken back. */
function Nothing({ what }: { what: string }) {
  return (
    <>
      <Trail parts={[{ name: "Projects" }]} />
      <Page title={`This ${what} isn't here`}>
        <Empty>
          <p>It may never have been, or not any more.</p>
          <ButtonLink href={placeOf.everything}>All projects</ButtonLink>
        </Empty>
      </Page>
    </>
  );
}

export const projects: Screen = {
  id: PROJECTS,
  label: "Projects",
  icon: (
    <Icon>
      <path d="M2 4.500h4l1.300 1.500H14v6.500H2z" />
    </Icon>
  ),
  place: "start",
  Component: Projects,
};
