// A session with its threads: the main line, and beside it the map of all of
// them and the one that is open. Where there is no room for both, one of them is
// on the screen: the address says which.

import type { Message, Project, Session } from "@goober/protocol";
import { useEffect, useMemo, useRef } from "react";
import { SessionScreen } from "../chat/session.tsx";
import { placeOf } from "../nav/places.ts";
import { focusAfterOpening } from "../settings/parts/messages.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { WaitingDot } from "../shell/icons.tsx";
import { MAIN, useThreads } from "./data/threads.ts";
import { countOf, type Threads } from "./data/tree.ts";
import { ThreadMap } from "./map.tsx";
import { Branches, BranchHere, StartThread } from "./marks.tsx";
import { BranchIcon, stateOf } from "./names.tsx";
import { ThreadView } from "./thread.tsx";
import "./threads.css";

const actions = (message: Message) => <BranchHere message={message} />;
const below = (message: Message) => <Branches message={message} />;

const NONE: Threads = new Map();

export function SessionThreads({
  session,
  project,
  at,
  map = false,
}: {
  session: Session;
  project: Project;
  /** The thread that is open. */
  at?: string | undefined;
  /** Nothing but the map, where there is no room for more. */
  map?: boolean;
}) {
  const { id } = session;
  const known = useThreads(id);
  const { threads = NONE, doing } = known ?? {};
  const isOpen = session.state === "open" && project.state === "open";
  const thread = at === undefined ? undefined : threads.get(at);
  const line = useMemo(() => ({ session: id }), [id]);
  const isBeside = at !== undefined || map;
  const aside = useRef<HTMLElement>(null);
  const isKnown = known !== undefined;
  useEffect(() => {
    if (!map || !isKnown) return;
    const here = aside.current?.querySelector<HTMLElement>("[aria-current]");
    focusAfterOpening(here);
  }, [map, isKnown]);
  return (
    <SessionScreen
      session={session}
      project={project}
      actions={isOpen ? actions : undefined}
      below={below}
      buttons={<StartThread line={line} />}
      tools={
        threads.size > 0 && <ToThreads session={id} threads={threads} at={at} />
      }
      besides={isBeside}
      aside={
        (threads.size > 0 || isBeside) && (
          <aside className="threads" aria-label="Threads" ref={aside}>
            {threads.size > 0 && doing && (
              <ThreadMap
                session={session}
                threads={threads}
                doing={doing}
                at={thread?.id}
              />
            )}
            {thread ? (
              <ThreadView
                session={session}
                project={project}
                threads={threads}
                thread={thread}
                isOpen={isOpen}
                actions={isOpen ? actions : undefined}
                below={below}
              />
            ) : (
              <div className="threads-empty">
                <p className="soft">
                  {at === undefined
                    ? "Pick a thread on the map, or branch from any message to begin one. Threads can branch too."
                    : known
                      ? "This thread isn't here. It may never have been, or not any more."
                      : "Looking for this thread."}
                </p>
                {isBeside && (
                  <ButtonLink href={placeOf.session(id)}>
                    Back to the main conversation
                  </ButtonLink>
                )}
              </div>
            )}
          </aside>
        )
      }
    />
  );
}

/** In the header, where the map is not on the screen. */
function ToThreads({
  session,
  threads,
  at,
}: {
  session: string;
  threads: Threads;
  at: string | undefined;
}) {
  const doing = useThreads(session)?.doing;
  const { all } = countOf(threads);
  const asking = [...(doing ?? [])].some(
    ([id, each]) => each === "asking" && id !== (at ?? MAIN),
  );
  return (
    <span className="to-threads">
      <ButtonLink weight="quiet" href={placeOf.threads(session)}>
        <BranchIcon />
        {all === 1 ? "1 thread" : `${all} threads`}
        {asking && (
          <span className="map-state" data-doing="asking">
            <WaitingDot />
            {stateOf(undefined, "asking")}
          </span>
        )}
      </ButtonLink>
    </span>
  );
}
