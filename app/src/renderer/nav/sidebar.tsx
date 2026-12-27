// What is beside the screen: the channels with their projects and sessions,
// the sections while the settings are open, or everything that runs beside the
// terminals. And the way to a new session, which
// is in the top bar of every screen.

import type { Session } from "@goober/protocol";
import { useEffect, useEffectEvent, useMemo } from "react";
import type { MenuChoice } from "../../preload/api.ts";
import { TodayMeter } from "../chat/cost.tsx";
import { toMessageBox } from "../home/start.tsx";
import { ChannelMark, ProjectMark } from "../identifiers/marks.tsx";
import {
  isNamesake,
  Name,
  plainName,
  SessionName,
} from "../identifiers/names.tsx";
import { WaitingCount } from "../inbox/count.tsx";
import { WaitingInProject } from "../inbox/on-project.tsx";
import { RunningNav } from "../running/list.tsx";
import { SearchButton, SmallSearchButton } from "../search/button.tsx";
import {
  RowState,
  stateOfMore,
  useProjectState,
  useSessionState,
} from "../session/state.tsx";
import { ButtonLink, PlusIcon } from "../settings/parts/parts.tsx";
import { SettingsNav } from "../settings/settings.tsx";
import { addressOf, useRoute } from "../shell/routes.ts";
import { Slot } from "../shell/slots.tsx";
import { TERMINALS } from "../terminal/place.ts";
import { useWaitingIn } from "../workarea/data/marks.ts";
import { WayAround } from "./around.tsx";
import { type ProjectBranch, tree } from "./data/arrange.ts";
import { useAll, useOne } from "./data/workspace.ts";
import "./nav.css";
import { goTo, PROJECTS, placeOf } from "./places.ts";
import { Ready } from "./ready.tsx";
import { useProjectMenu, useSessionMenu } from "./row-menu.tsx";

/** Sessions of a project in the tree. The rest are on the project's page. */
const MOST_SESSIONS = 8;

export function Sidebar() {
  const { screen } = useRoute();
  return (
    <>
      <Slot name="actions">
        <WaitingCount />
        <SmallSearchButton />
        <NewSessionButton />
      </Slot>
      <Slot name="meters">
        <TodayMeter />
      </Slot>
      <WayAround />
      <SearchButton />
      {screen === "settings" ? (
        <SettingsNav />
      ) : screen === TERMINALS ? (
        <RunningNav />
      ) : (
        <Tree />
      )}
    </>
  );
}

/**
 * In the project that is open, or in the one the user picks. The menu of the
 * app has the same, and there it works before there is any project: the screen
 * says what comes first.
 */
function NewSessionButton() {
  const here = useHere();
  const projects = useAll("projects");
  const address = placeOf.newSession(here.project);
  const choose = useEffectEvent((choice: MenuChoice) => {
    if (choice === "new_session" && !toMessageBox()) goTo(address);
    if (choice === "home") goTo(placeOf.home);
    if (choice === "running") goTo(addressOf(TERMINALS));
    if (choice === "back") history.back();
    if (choice === "forward") history.forward();
  });
  useEffect(() => window.goober.onMenu((choice) => choose(choice)), []);
  const some = [...projects.values()].some(({ state }) => state === "open");
  // The page of an open project has its own, right below this one. And a session
  // that is still to begin is one already.
  const own =
    [placeOf.projectPage, placeOf.newIn].some(
      (address) => location.hash === address(here.project ?? ""),
    ) && projects.get(here.project ?? "")?.state === "open";
  if (!some || own) return null;
  return (
    <ButtonLink
      href={address}
      aria-label="New session"
      title="New session, Command and N"
      aria-keyshortcuts="Meta+N"
      onClick={(event) => {
        if (toMessageBox()) event.preventDefault();
      }}
    >
      <PlusIcon />
      <span className="new-session-word">New session</span>
    </ButtonLink>
  );
}

/** What the address is about, with what it belongs to. */
export function useHere(): {
  channel?: string | undefined;
  project?: string | undefined;
  session?: string | undefined;
} {
  const { screen, rest } = useRoute();
  const [kind, id = ""] = screen === PROJECTS ? rest : [];
  const session = useOne("sessions", kind === "session" ? id : "");
  if (kind === "session") return { session: id, project: session?.project_id };
  if (kind === "project") return { project: id };
  if (kind === "channel") return { channel: id };
  return {};
}

function Tree() {
  const channels = useAll("channels");
  const projects = useAll("projects");
  const sessions = useAll("sessions");
  const branches = useMemo(
    () => tree(channels, projects, sessions),
    [channels, projects, sessions],
  );
  const here = useHere();
  return (
    <div className="tree" data-tour-part="nav-tree">
      <Ready>
        {branches.length === 0 &&
          (channels.size === 0 ? (
            <p className="empty">
              Your channels and projects will be here. A new project makes the
              first channel too.
            </p>
          ) : (
            <div className="empty tree-archived">
              <p>
                All your channels are archived, so there is nothing to show
                here.
              </p>
              <ButtonLink href={placeOf.everything}>Show archived</ButtonLink>
            </div>
          ))}
        <ul>
          {branches.map(({ channel, projects }) => (
            <li key={channel.id}>
              <a
                className="tree-item tree-channel"
                href={placeOf.channel(channel.id)}
                aria-current={here.channel === channel.id ? "page" : undefined}
              >
                <ChannelMark color={channel.color} icon={channel.icon} />
                <Name of={channel.name} />
              </a>
              {projects.length > 0 && (
                <ul>
                  {projects.map((branch) => (
                    <ProjectItem
                      key={branch.project.id}
                      {...branch}
                      open={
                        here.session === undefined &&
                        here.project === branch.project.id
                      }
                      session={here.session}
                    />
                  ))}
                </ul>
              )}
            </li>
          ))}
        </ul>
        <div className="tree-new">
          <ButtonLink weight="quiet" href={placeOf.newProject(here.channel)}>
            <PlusIcon />
            New project
          </ButtonLink>
          <ButtonLink weight="quiet" href={placeOf.newChannel}>
            <PlusIcon />
            New channel
          </ButtonLink>
        </div>
      </Ready>
    </div>
  );
}

function ProjectItem({
  project,
  sessions,
  open,
  session,
}: ProjectBranch & { open: boolean; session: string | undefined }) {
  // The one that is open is always there.
  const shown = sessions.filter(
    ({ id }, at) => at < MOST_SESSIONS || id === session,
  );
  const { id, name, color, icon } = project;
  const [only] = sessions;
  // They have one name, so they have one row until there is more to tell apart.
  const both =
    sessions.length === 1 && isNamesake(only, project) ? only : undefined;
  const state = useProjectState(id, both);
  const menu = useProjectMenu(project, both);
  const isHere = open || (both !== undefined && both.id === session);
  return (
    <li>
      <div className="tree-line" {...menu.on}>
        {menu.field ? (
          <span className="tree-item tree-project">
            <ProjectMark color={color} icon={icon} />
            {menu.field}
          </span>
        ) : (
          <a
            className="tree-item tree-project"
            href={both ? placeOf.session(both.id) : placeOf.project(id)}
            aria-current={isHere ? "page" : undefined}
          >
            <ProjectMark color={color} icon={icon} />
            <Name of={name} />
            {state !== undefined && <RowState state={state} />}
          </a>
        )}
        {/* There is room for one mark, and somebody who waits comes first. */}
        {state?.mark !== "waits" && (
          <WaitingInProject project={project} sessions={sessions} />
        )}
        {menu.button}
        <a
          className="tree-plus"
          href={placeOf.newIn(id)}
          aria-label={`New session in ${plainName(name)}`}
          title="New session"
        >
          <PlusIcon />
        </a>
      </div>
      {menu.over}
      {sessions.length > 0 && !both && (
        <ul>
          {shown.map((each) => (
            <SessionItem
              key={each.id}
              session={each}
              open={each.id === session}
            />
          ))}
          {sessions.length > shown.length && (
            <MoreItem
              project={id}
              sessions={sessions.filter((each) => !shown.includes(each))}
            />
          )}
        </ul>
      )}
    </li>
  );
}

/** Those without a row of their own. What waits there is not out of sight. */
function MoreItem({
  project,
  sessions,
}: {
  project: string;
  sessions: readonly Session[];
}) {
  const state = stateOfMore(useWaitingIn(sessions, project));
  return (
    <li>
      <a
        className="tree-item tree-session soft"
        href={placeOf.projectPage(project)}
      >
        {sessions.length} more
        {state !== undefined && <RowState state={state} />}
      </a>
    </li>
  );
}

function SessionItem({ session, open }: { session: Session; open: boolean }) {
  const state = useSessionState(session);
  const menu = useSessionMenu(session);
  return (
    <li>
      <div className="tree-own" {...menu.on}>
        {menu.field ? (
          <span className="tree-item tree-session">{menu.field}</span>
        ) : (
          <a
            className="tree-item tree-session"
            href={placeOf.session(session.id)}
            aria-current={open ? "page" : undefined}
          >
            <SessionName of={session} />
            {state !== undefined && <RowState state={state} />}
          </a>
        )}
        {menu.button}
      </div>
      {menu.over}
    </li>
  );
}
