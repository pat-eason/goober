// The screen for channels, projects and sessions. Each of them has a page, and
// without an address of one it shows all of them, also those that are archived
// or closed.

import { StartScreen } from "../home/home.tsx";
import { Name, SessionName } from "../identifiers/names.tsx";
import { ChannelSettings } from "../settings/channel.tsx";
import { ButtonLink, Empty, Page } from "../settings/parts/parts.tsx";
import { ProjectSettings } from "../settings/project.tsx";
import { SessionSettings } from "../settings/session.tsx";
import type { Screen } from "../shell/screens.ts";
import { SessionThreads } from "../threads/session.tsx";
import { NewProject } from "../workspaces/new-project.tsx";
import { useOne } from "./data/workspace.ts";
import { Everything } from "./everything.tsx";
import { FolderIcon } from "./icons.tsx";
import { NewChannel } from "./new.tsx";
import { PROJECTS, placeOf } from "./places.ts";
import { ProjectPage } from "./project.tsx";
import { Ready } from "./ready.tsx";
import { Trail } from "./trail.tsx";

/** What a session shows beside its main line, which stays as it is meanwhile. */
const BESIDE = ["thread", "threads"];

function Projects({ rest }: { rest: readonly string[] }) {
  const [kind, id, part = ""] = rest;
  const isBeside = kind === "session" && BESIDE.includes(part);
  return (
    <Ready>
      <Place key={(isBeside ? [kind, id] : rest).join("/")} rest={rest} />
    </Ready>
  );
}

function Place({ rest }: { rest: readonly string[] }) {
  const [kind, id = "", part, thread] = rest;
  switch (kind) {
    case undefined:
      return <Everything />;
    case "channel":
      return <OfChannel id={id} />;
    case "project":
      return <OfProject id={id} settings={part === "settings"} />;
    case "session":
      return <OfSession id={id} part={part} thread={thread} />;
    case "new-channel":
      return <NewChannel />;
    case "new-project":
      return <NewProject channel={id} from={rest.slice(2)} />;
    case "new-session":
      return <StartScreen name="New session" project={id || undefined} />;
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

function OfSession({
  id,
  part,
  thread,
}: {
  id: string;
  part: string | undefined;
  thread: string | undefined;
}) {
  const session = useOne("sessions", id);
  const project = useOne("projects", session?.project_id ?? "");
  if (session === undefined || project === undefined)
    return <Nothing what="session" />;
  const title = <SessionName of={session} />;
  const trail = [
    { name: <Name of={project.name} />, href: placeOf.project(project.id) },
  ];
  return part === "settings" ? (
    <>
      <Trail
        parts={[...trail, { name: title, href: placeOf.session(id) }, SETTINGS]}
      />
      <SessionSettings session={session} project={project} />
    </>
  ) : (
    <>
      {/* Which thread is open is beside it, on the map and above the thread. */}
      <Trail
        parts={[
          ...trail,
          part === undefined
            ? { name: title }
            : { name: title, href: placeOf.session(id) },
        ]}
      />
      <SessionThreads
        session={session}
        project={project}
        at={part === "thread" ? thread : undefined}
        map={part === "threads"}
      />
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
