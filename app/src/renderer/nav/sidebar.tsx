// What is beside the screen: the channels with their projects and sessions,
// the sections while the settings are open, or everything that runs beside the
// terminals. And the way to a new session, which
// is in the top bar of every screen.

import type { Session } from "@goober/protocol";
import { useEffect, useEffectEvent, useMemo, useRef } from "react";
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
import { WaitingInChannel, WaitingInProject } from "../inbox/on-project.tsx";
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
import {
  type ShownChannel,
  type ShownProject,
  shownOf,
  tree,
} from "./data/arrange.ts";
import { useFolded } from "./data/folds.ts";
import { useAll, useOne } from "./data/workspace.ts";
import { type Foldable, FoldButton, turnByKey } from "./fold-button.tsx";
import { WrittenMark } from "./written.tsx";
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
  const folded = useFolded();
  const { project, session } = here;
  const shown = useMemo(
    () => shownOf(branches, folded, { project, session } as typeof here),
    [branches, folded, project, session],
  );
  const all = useMemo(
    () => ({
      channels: branches.map(({ channel }) => channel.id),
      projects: branches.flatMap(({ projects }) =>
        projects.map(({ project }) => project.id),
      ),
    }),
    [branches],
  );
  const list = useRef<HTMLDivElement>(null);
  useInSight(list, here.channel ?? session ?? project, shown);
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
        <div className="tree-list" ref={list}>
          <ul>
            {shown.map((branch) => (
              <li key={branch.channel.id}>
                <ChannelLine
                  {...branch}
                  isHere={here.channel === branch.channel.id}
                  folding={{
                    id: branch.channel.id,
                    isFolded: folded.has(branch.channel.id),
                    all: all.channels,
                  }}
                />
                {branch.projects.length > 0 && (
                  <ul>
                    {branch.projects.map((branch) => (
                      <ProjectItem
                        key={branch.project.id}
                        {...branch}
                        open={
                          session === undefined && project === branch.project.id
                        }
                        session={session}
                        folding={{
                          id: branch.project.id,
                          isFolded: folded.has(branch.project.id),
                          all: all.projects,
                        }}
                      />
                    ))}
                  </ul>
                )}
              </li>
            ))}
          </ul>
        </div>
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

/**
 * Whoever comes to a place in another way than by its row sees the row all the same.
 * It is once for each place: nothing moves under the pointer when a row comes.
 */
function useInSight(
  list: React.RefObject<HTMLElement | null>,
  place: string | undefined,
  /** The row can come later than the address. */
  shown: readonly ShownChannel[],
): void {
  const seen = useRef<string>(undefined);
  // biome-ignore lint/correctness/useExhaustiveDependencies: with each new list it is looked for again.
  useEffect(() => {
    if (place === seen.current) return;
    const row = list.current?.querySelector("[aria-current]");
    if (place !== undefined && !row) return;
    seen.current = place;
    row?.scrollIntoView({ block: "nearest" });
  }, [list, place, shown]);
}

function ChannelLine({
  channel: { id, name, color, icon },
  projects,
  hidden,
  isHere,
  folding,
}: ShownChannel & { isHere: boolean; folding: Foldable }) {
  const isEmpty = projects.length + hidden.length === 0;
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: the keys are those of the link and the button in it.
    <div
      className="tree-line tree-head"
      onKeyDown={(event) => {
        if (!isEmpty && turnByKey(folding, event.key)) event.preventDefault();
      }}
    >
      {!isEmpty && (
        <FoldButton of={folding} inside="projects" name={plainName(name)} />
      )}
      <a
        className="tree-item tree-channel"
        href={placeOf.channel(id)}
        aria-current={isHere ? "page" : undefined}
      >
        <ChannelMark color={color} icon={icon} />
        <Name of={name} />
        <Hidden count={hidden.length} />
      </a>
      <WaitingInChannel
        name={name}
        hidden={hidden.map(({ project }) => project)}
      />
    </div>
  );
}

/** How many rows are folded. The button says to a screen reader that they are. */
const Hidden = ({ count }: { count: number }) =>
  count > 0 && (
    <span className="tree-hidden" aria-hidden="true">
      {count.toLocaleString("en")}
    </span>
  );

function ProjectItem({
  project,
  sessions,
  hidden,
  open,
  session,
  folding,
}: ShownProject & {
  open: boolean;
  session: string | undefined;
  folding: Foldable;
}) {
  // The one that is open is always there.
  const shown = sessions.filter(
    ({ id }, at) => at < MOST_SESSIONS || id === session,
  );
  const { id, name, color, icon } = project;
  const [only, another] = [...sessions, ...hidden];
  // They have one name, so they have one row until there is more to tell apart.
  const both =
    another === undefined && isNamesake(only, project) ? only : undefined;
  const folds = only === undefined || both ? undefined : folding;
  const state = useProjectState(id, both, hidden);
  const menu = useProjectMenu(project, both, folds);
  const isHere = open || (both !== undefined && both.id === session);
  return (
    <li>
      <div className="tree-line" {...menu.on}>
        {folds && !menu.field && (
          <FoldButton of={folds} inside="sessions" name={plainName(name)} />
        )}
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
            {folds && <Hidden count={hidden.length} />}
            {state !== undefined && <RowState state={state} />}
            {state === undefined && both && (
              <WrittenMark session={both.id} open={isHere} />
            )}
          </a>
        )}
        {/* There is room for one mark, and somebody who waits comes first. */}
        {state?.mark !== "waits" && (
          <WaitingInProject
            project={project}
            sessions={both ? [both] : sessions}
          />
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
            {state === undefined ? (
              <WrittenMark session={session.id} open={open} />
            ) : (
              <RowState state={state} />
            )}
          </a>
        )}
        {menu.button}
      </div>
      {menu.over}
    </li>
  );
}
