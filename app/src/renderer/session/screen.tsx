// A session on the screen, and one that is still to begin: the work area with
// all that is open in it. Each has its own arrangement, and it is as the user
// left it.

import type { Project, Session } from "@goober/protocol";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { WithDrawer } from "../drawer/drawer.tsx";
import { isNamesake, Name, SessionName } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { call } from "../shell/engine.ts";
import { useThreads } from "../threads/data/threads.ts";
import { WorkArea } from "../workarea/area.tsx";
import type { Area } from "../workarea/data/area.ts";
import { areaOf, useArea } from "../workarea/data/areas.ts";
import "../workarea/kinds/all.ts";
import { KIND_WORDS } from "../workarea/kinds/icon.tsx";
import { fullName, useFacts } from "../workarea/kinds/kinds.ts";
import { frontOf, stackOf } from "../workarea/layout/tree.ts";
import { CopyLine } from "../workspaces/copy-line.tsx";
import { useAddress } from "./address.ts";
import "./session.css";

const nameOf = (project: Project) => ({
  name: <Name of={project.name} />,
  href: placeOf.projectPage(project.id),
});

export function SessionWork({
  session,
  project,
}: {
  session: Session;
  project: Project;
}) {
  const { id } = session;
  const place = useMemo(() => ({ session: id }), [id]);
  // The tabs of threads are called by what they are, whatever is in front.
  useThreads(id);
  useEffect(() => {
    // The engine keeps which one was shown last. Nothing is lost without it.
    call("work_layout.touch", { place: { session: id } }).catch(() => {});
  }, [id]);
  return (
    <Work
      place={place}
      project={project}
      session={session}
      title={<SessionName of={session} />}
      crumbs={(tab) => (
        <Trail
          parts={[
            nameOf(project),
            ...(isNamesake(session, project)
              ? []
              : [
                  {
                    name: <SessionName of={session} />,
                    ...(tab !== undefined && { href: placeOf.thread(id) }),
                  },
                ]),
            ...(tab === undefined ? [] : [{ name: tab }]),
          ]}
        />
      )}
    />
  );
}

/** The session comes with the first message. */
export function NewWork({ project }: { project: Project }) {
  const { id } = project;
  const place = useMemo(() => ({ new: id }), [id]);
  return (
    <Work
      place={place}
      project={project}
      title={NEW_SESSION}
      crumbs={(tab) => (
        <Trail
          parts={[
            nameOf(project),
            { name: NEW_SESSION },
            ...(tab === undefined ? [] : [{ name: tab }]),
          ]}
        />
      )}
    />
  );
}

const NEW_SESSION = "New session";

function Work({
  place,
  project,
  session,
  title,
  crumbs,
}: {
  place: { session: string } | { new: string };
  project: Project;
  /** What has a drawer. One that is still to begin has none. */
  session?: Session;
  title: ReactNode;
  /** With the name of the tab in use, if that is not the session's own. */
  crumbs: (tab: ReactNode) => ReactNode;
}) {
  // What the user came from. If the keyboard is somewhere else by the time that
  // the tabs are here, it stays there.
  const [from] = useState(() => document.activeElement);
  const work = (isSized: boolean) => (
    <WorkArea
      place={place}
      project={project.id}
      label="Work area"
      isBesideSized={isSized}
    >
      <Address area={areaOf(place)} from={from} />
    </WorkArea>
  );
  return (
    <div className="workspace">
      <h1 className="unseen">{title}</h1>
      <Crumbs place={place} crumbs={crumbs} />
      <CopyLine project={project} />
      {session === undefined ? (
        work(false)
      ) : (
        <WithDrawer session={session} project={project}>
          {work}
        </WithDrawer>
      )}
    </div>
  );
}

/** After the tabs in the page, so that they are there when it leads to one. */
function Address({ area, from }: { area: Area; from: Element | null }) {
  useAddress(area, from);
  return null;
}

/** The top bar says where the user is, and that is the tab in use. */
function Crumbs({
  place,
  crumbs,
}: {
  place: { session: string } | { new: string };
  crumbs: (tab: ReactNode) => ReactNode;
}) {
  const { layout, inUse } = useArea(place).state;
  const facts = useFacts();
  const tab = layout && frontOf(stackOf(layout, inUse));
  if (tab === undefined || tab.kind === "session") return crumbs(undefined);
  // It has the name of the session, which is there already.
  if (tab.kind === "plan") return crumbs(KIND_WORDS.plan);
  const name = fullName(facts(tab.kind, tab.ref));
  return crumbs(
    <bdi className="name" title={name}>
      {name}
    </bdi>,
  );
}
