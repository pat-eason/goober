// The sessions to go on with, and what goes on in them. Their order stays as it
// was when the screen opened, so that no row moves away from under the pointer.

import type { RecentSession, SessionDoing } from "@goober/protocol";
import { useEffect, useId, useRef, useState } from "react";
import { marked, written } from "../identifiers/names.tsx";
import { listen, useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { call, useEngineStatus } from "../shell/engine.ts";
import { WaitingDot } from "../shell/icons.tsx";
import { ago } from "./when.ts";

/** Rows on the screen. */
const SHOWN = 5;
/** Several events come at once. */
const TOGETHER = 200;

const full = new Intl.DateTimeFormat("en", {
  dateStyle: "full",
  timeStyle: "short",
});

const DOING: Record<SessionDoing, string | undefined> = {
  quiet: undefined,
  writing: "an agent is writing",
  asking: "waits for your answer",
};

interface Recent {
  at: number;
  items: readonly RecentSession[];
}

/** Undefined until it is known, and what was known stays. */
function useRecent(): Recent | undefined {
  const connected = useEngineStatus().state === "connected";
  const [recent, setRecent] = useState<Recent>();
  const order = useRef<readonly string[]>([]);
  useEffect(() => {
    if (!connected) return;
    let wanted = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      timer = undefined;
      try {
        const { value } = await call("session.recent", {});
        if (!wanted) return;
        const place = ({ id }: RecentSession) => {
          const at = order.current.indexOf(id);
          return at < 0 ? order.current.length : at;
        };
        const items = value.toSorted((a, b) => place(a) - place(b));
        order.current = items.map(({ id }) => id);
        setRecent({ at: Date.now(), items });
      } catch {
        // The next event asks again, and so does a new connection.
      }
    };
    const later = () => {
      timer ??= setTimeout(ask, TOGETHER);
    };
    void ask();
    const stop = listen((message) => {
      if (message.push === "event" && isAbout(message.kind)) later();
    });
    // What "6 min" means has changed as well by then.
    window.addEventListener("focus", later);
    return () => {
      wanted = false;
      clearTimeout(timer);
      stop();
      window.removeEventListener("focus", later);
    };
  }, [connected]);
  return recent;
}

/** Those of a closed project or an archived channel are not to go on with. */
const isAbout = (kind: string): boolean =>
  ["message.", "burst.", "session.", "project.", "channel."].some((each) =>
    kind.startsWith(each),
  );

export function RecentSessions() {
  const heading = useId();
  const recent = useRecent();
  const sessions = useAll("sessions");
  const projects = useAll("projects");
  const items = (recent?.items ?? []).filter(({ id }) => sessions.has(id));
  if (recent === undefined || items.length === 0) return null;
  return (
    <section className="home-recent" aria-labelledby={heading}>
      <h2 id={heading}>Pick up where you left off</h2>
      <ul>
        {items.slice(0, SHOWN).map((item) => {
          const session = sessions.get(item.id);
          const project = projects.get(session?.project_id ?? "");
          return (
            <Row
              key={item.id}
              item={item}
              title={session?.title}
              project={written(project?.name)}
              now={recent.at}
            />
          );
        })}
      </ul>
      {items.length > SHOWN && (
        <a className="home-more" href={placeOf.everything}>
          All projects
        </a>
      )}
    </section>
  );
}

function Row({
  item: { id, doing, first_words, last_at },
  title,
  project,
  now,
}: {
  item: RecentSession;
  title: Parameters<typeof written>[0];
  project: string;
  now: number;
}) {
  const name = written(title) || first_words;
  const state = DOING[doing];
  return (
    <li>
      <a href={placeOf.session(id)} data-doing={doing}>
        <span className="home-track">
          {doing === "asking" && <WaitingDot />}
        </span>
        <span className="home-what">
          {name ? (
            <bdi className="name" title={marked(name)}>
              {marked(name)}
            </bdi>
          ) : (
            <span className="name untitled">Untitled session</span>
          )}{" "}
          <span className="soft">
            {project !== "" && (
              <>
                in <bdi>{marked(project)}</bdi>
              </>
            )}
            {state !== undefined && `${project === "" ? "" : ", "}${state}`}
          </span>
        </span>
        <time
          className="code soft"
          dateTime={new Date(last_at).toISOString()}
          title={full.format(last_at)}
        >
          {ago(last_at, now)}
        </time>
      </a>
    </li>
  );
}
