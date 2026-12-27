// The sessions to go on with, and what goes on in them. Their order stays as it
// was when the screen opened, so that no row moves away from under the pointer.

import type { RecentSession, Session, StoredText } from "@goober/protocol";
import { useEffect, useId, useState, useSyncExternalStore } from "react";
import {
  marked,
  plainName,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { recentSessions, useSessionState } from "../session/state.tsx";
import { Mark } from "../workarea/state-mark.tsx";
import { ago } from "./when.ts";

/** Rows on the screen. */
const SHOWN = 5;
/** Agents that are named in a row, and the rest is a number. */
const NAMED = 2;

const full = new Intl.DateTimeFormat("en", {
  dateStyle: "full",
  timeStyle: "short",
});
const list = new Intl.ListFormat("en");

/** Undefined until it is known, and what was known stays. */
function useRecent() {
  const recent = useSyncExternalStore(recentSessions.watch, recentSessions.now);
  /** Of the first answer that counts, and what came since. */
  const [order, setOrder] = useState<readonly string[]>([]);
  /** One from before this doesn't count: something may have changed since. */
  const [from] = useState(() => (recentSessions.isFresh() ? 0 : Date.now()));
  useEffect(() => {
    // What "6 min" means has changed as well by then.
    const again = () => recentSessions.soon();
    again();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, []);
  if (recent === undefined) return undefined;
  const items = inOrder(recent.items, order);
  const ids = items.map(({ id }) => id);
  const isInPlace = recent.at >= from;
  if (isInPlace && ids.join() !== order.join()) setOrder(ids);
  return { at: recent.at, items, isInPlace };
}

/** New ones come after those that have a place. */
function inOrder(
  items: readonly RecentSession[],
  order: readonly string[],
): readonly RecentSession[] {
  const place = ({ id }: RecentSession) => {
    const at = order.indexOf(id);
    return at < 0 ? order.length : at;
  };
  return items.toSorted((a, b) => place(a) - place(b));
}

export function RecentSessions() {
  const heading = useId();
  const recent = useRecent();
  const sessions = useAll("sessions");
  const projects = useAll("projects");
  const agents = useAll("agents");
  const items = (recent?.items ?? []).flatMap((item) => {
    const session = sessions.get(item.id);
    return session === undefined ? [] : [{ item, session }];
  });
  if (recent === undefined || items.length === 0) return null;
  return (
    <section className="home-recent" aria-labelledby={heading}>
      <h2 id={heading}>Pick up where you left off</h2>
      <ul aria-busy={!recent.isInPlace}>
        {items.slice(0, SHOWN).map(({ item, session }) => (
          <Row
            key={item.id}
            session={session}
            project={written(projects.get(session.project_id)?.name)}
            agents={namesOf(
              session.agents.flatMap((id) => agents.get(id)?.name ?? []),
            )}
            last={item.last_at}
            now={recent.at}
          />
        ))}
      </ul>
      {items.length > SHOWN && (
        <a className="home-more" href={placeOf.everything}>
          All projects
        </a>
      )}
    </section>
  );
}

/** "Margo and Finch", and with more of them "Margo, Finch, and 2 others". */
function namesOf(names: readonly StoredText[]): string {
  const shown = names.slice(0, NAMED).map((name) => plainName(name));
  const rest = names.length - shown.length;
  if (rest > 0) shown.push(rest === 1 ? "1 other" : `${rest} others`);
  return list.format(shown);
}

function Row({
  session,
  project,
  agents,
  last,
  now,
}: {
  session: Session;
  project: string;
  agents: string;
  /** When something was last said in it. */
  last: number;
  now: number;
}) {
  const state = useSessionState(session);
  return (
    <li>
      <a href={placeOf.session(session.id)}>
        <span className="home-track">
          {state?.mark !== undefined && <Mark state={state.mark} />}
        </span>
        <span className="home-what">
          <SessionName of={session} />{" "}
          <span className="soft">
            {project !== "" && (
              <>
                in <bdi>{marked(project)}</bdi>
              </>
            )}
            {agents !== "" && ` with ${agents}`}
          </span>
        </span>
        {/* It is never cut, however long the name is. */}
        {state !== undefined && (
          <span className="home-state">
            <span className="unseen">, </span>
            {state.words}
          </span>
        )}
        <time
          className="code soft"
          dateTime={new Date(last).toISOString()}
          title={full.format(last)}
        >
          {ago(last, now)}
        </time>
      </a>
    </li>
  );
}
