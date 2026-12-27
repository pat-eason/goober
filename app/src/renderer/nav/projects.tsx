// The screen for channels, projects and sessions. Each of them has a page, and
// without an address of one it shows all of them, also those that are archived
// or closed.

import { StartScreen } from "../home/home.tsx";
import { isNamesake, Name, SessionName } from "../identifiers/names.tsx";
import { GoOn } from "../session/go-on.tsx";
import { NewWork, SessionWork } from "../session/screen.tsx";
import { ChannelSettings } from "../settings/channel.tsx";
import { ButtonLink, Empty, Page } from "../settings/parts/parts.tsx";
import { ProjectSettings } from "../settings/project.tsx";
import { SessionSettings } from "../settings/session.tsx";
import type { Screen } from "../shell/screens.ts";
import { NewProject } from "../workspaces/new-project.tsx";
import { useOne } from "./data/workspace.ts";
import { Everything } from "./everything.tsx";
import { FolderIcon } from "./icons.tsx";
import { NewChannel } from "./new.tsx";
import { NEW, PAGE, PROJECTS, placeOf } from "./places.ts";
import { ProjectPage } from "./project.tsx";
import { Ready } from "./ready.tsx";
import { Trail } from "./trail.tsx";

const SETTINGS = "settings";

function Projects({ rest }: { rest: readonly string[] }) {
  const [kind, id, part] = rest;
  // What comes after a session is a tab in it, and going to one keeps the rest.
  const isInside = kind === "session" && part !== SETTINGS;
  return (
    <Ready>
      <Place key={(isInside ? [kind, id] : rest).join("/")} rest={rest} />
    </Ready>
  );
}

function Place({ rest }: { rest: readonly string[] }) {
  const [kind, id = "", part] = rest;
  switch (kind) {
    case undefined:
      return <Everything />;
    case "channel":
      return <OfChannel id={id} />;
    case "project":
      return <OfProject id={id} part={part} />;
    case "session":
      return <OfSession id={id} settings={part === SETTINGS} />;
    case "new-channel":
      return <NewChannel />;
    case "new-project":
      return <NewProject channel={id} from={rest.slice(2)} />;
    case "new-project-in":
      return <NewProject key={id} repository={id} />;
    case "new-project-with-tool":
      return <NewProject key={kind} withTool />;
    case "new-session":
      return <StartScreen name="New session" project={id || undefined} />;
    default:
      return <Nothing what="page" />;
  }
}

const SETTINGS_PAGE = { name: "Settings" };

function OfChannel({ id }: { id: string }) {
  const channel = useOne("channels", id);
  if (channel === undefined) return <Nothing what="channel" />;
  return (
    <>
      <Trail parts={[{ name: <Name of={channel.name} /> }, SETTINGS_PAGE]} />
      <ChannelSettings channel={channel} />
    </>
  );
}

function OfProject({ id, part }: { id: string; part: string | undefined }) {
  const project = useOne("projects", id);
  const channel = useOne("channels", project?.channel_id ?? "");
  if (project === undefined) return <Nothing what="project" />;
  // Nothing begins in one that is closed.
  if (part === NEW && project.state === "open")
    return <NewWork project={project} />;
  if (part !== PAGE && part !== SETTINGS) return <GoOn project={project} />;
  const its = {
    name: <Name of={channel?.name} />,
    href: placeOf.channel(project.channel_id),
  };
  const name = <Name of={project.name} />;
  return part === SETTINGS ? (
    <>
      <Trail
        parts={[its, { name, href: placeOf.projectPage(id) }, SETTINGS_PAGE]}
      />
      <ProjectSettings project={project} />
    </>
  ) : (
    <>
      <Trail parts={[its, { name }]} />
      <ProjectPage project={project} />
    </>
  );
}

function OfSession({ id, settings }: { id: string; settings: boolean }) {
  const session = useOne("sessions", id);
  const project = useOne("projects", session?.project_id ?? "");
  if (session === undefined || project === undefined)
    return <Nothing what="session" />;
  if (!settings) return <SessionWork session={session} project={project} />;
  return (
    <>
      <Trail
        parts={[
          ...(isNamesake(session, project)
            ? []
            : [
                {
                  name: <Name of={project.name} />,
                  href: placeOf.projectPage(project.id),
                },
              ]),
          { name: <SessionName of={session} />, href: placeOf.session(id) },
          SETTINGS_PAGE,
        ]}
      />
      <SessionSettings session={session} project={project} />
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
  icon: <FolderIcon />,
  place: "start",
  Component: Projects,
};
