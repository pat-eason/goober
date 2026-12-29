// The two kinds of tabs that show a session: its main line, and one thread with
// the map of all of them above it. They stand side by side in the work area, and
// each can be read without the other.

import type { Message, Project, Session } from "@goober/protocol";
import {
  type ReactNode,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { SessionScreen } from "../chat/session.tsx";
import { MessageWithDecision } from "../decisions/under.tsx";
import { placeOf } from "../nav/places.ts";
import { AskAgents } from "../session/ask.tsx";
import { useLimitsFirst, useUnits } from "../settings/limits-first.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { AfterFirst } from "../setup/after-first.tsx";
import { watchTokens } from "../shell/tokens/watch.ts";
import { ToPlan } from "../tasks/to-plan.tsx";
import { MessageWithTasks } from "../tasks/under.tsx";
import { WroteLine } from "../workarea/plan/documents/wrote.tsx";
import { MAIN, useThreads } from "./data/threads.ts";
import { countOf, type Threads } from "./data/tree.ts";
import { useLeadsTo } from "./leads-to.ts";
import { Asking, ThreadMap } from "./map.tsx";
import { Branches, BranchHere, StartThread } from "./marks.tsx";
import { BranchIcon } from "./names.tsx";
import { noteShown, openThreads, toLine } from "./open.ts";
import { Path, ThreadView } from "./thread.tsx";
import "./threads.css";

function LeadsOn({ message }: { message: Message }) {
  const way = useLeadsTo();
  return way && <way.FromMessage message={message} />;
}

const actions = (message: Message) => (
  <>
    <LeadsOn message={message} />
    <BranchHere message={message} />
  </>
);
const says = (
  message: Message,
  text: string,
  whole: ReactNode,
  made: ReactNode,
) => (
  <MessageWithDecision {...{ message, text, made }}>
    <MessageWithTasks {...{ message, text, made }}>{whole}</MessageWithTasks>
  </MessageWithDecision>
);
const made = (message: Message) => <WroteLine message={message} />;
const below = (message: Message) => (
  <>
    <Branches message={message} />
    <AfterFirst message={message} />
  </>
);

const NONE: Threads = new Map();
const NOBODY: readonly string[] = [];

interface TabProps {
  session: Session;
  project: Project;
  /** Each time this grows, the keyboard comes here. */
  turned: number;
}

const isOpenIn = ({ session, project }: TabProps): boolean =>
  session.state === "open" && project.state === "open";

export function MainLine(props: TabProps) {
  const { id } = props.session;
  const threads = useThreads(id)?.threads ?? NONE;
  const line = useMemo(() => ({ session: id }), [id]);
  const way = useLeadsTo();
  return (
    <SessionScreen
      {...props}
      actions={isOpenIn(props) ? actions : undefined}
      says={says}
      made={made}
      below={below}
      alone={<AskAgents {...props} />}
      buttons={<StartThread line={line} />}
      tools={
        <>
          <ToPlan session={props.session} />
          {threads.size > 0 && <ToThreads session={id} threads={threads} />}
          {way && isOpenIn(props) && (
            <way.FromTop session={props.session} project={props.project} />
          )}
        </>
      }
    />
  );
}

export function OneThread({
  thread: id,
  ...props
}: TabProps & { thread: string }) {
  const { session, project, turned } = props;
  const known = useThreads(session.id);
  const { threads = NONE, doing } = known ?? {};
  const isOpen = isOpenIn(props);
  const thread = threads.get(id);
  // Whoever opens it wants to talk to somebody. A closed one is only to read.
  useLimitsFirst(useUnits(isOpen ? session.agents : NOBODY));
  useEffect(() => noteShown(session.id, id), [session.id, id]);
  const tab = useRef<HTMLDivElement>(null);
  const isLow = useIsLow(tab);
  return (
    <div className="threads" ref={tab} data-low={isLow || undefined}>
      {threads.size > 0 && doing && (
        <ThreadMap
          session={session}
          threads={threads}
          doing={doing}
          at={id}
          isLow={isLow}
          path={
            thread && <Path session={session} threads={threads} thread={id} />
          }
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
          says={says}
          made={made}
          below={below}
          turned={turned}
        />
      ) : (
        <div className="threads-empty">
          <p className="soft">
            {known
              ? "This thread isn't here. It may never have been, or not any more."
              : "Looking for this thread."}
          </p>
          {known && (
            <ButtonLink
              href={placeOf.thread(session.id)}
              onClick={toLine(session.id, undefined, id)}
            >
              Back to the main conversation
            </ButtonLink>
          )}
        </div>
      )}
    </div>
  );
}

/** Whether the map would take the room of what is said below it. */
function useIsLow(tab: RefObject<HTMLElement | null>): boolean {
  const [isLow, setLow] = useState(false);
  useLayoutEffect(() => {
    const it = tab.current;
    if (it === null) return;
    const read = () => {
      const scale = getComputedStyle(it).getPropertyValue("--text-scale");
      // As in threads.css: with less than this the map has two rows at most.
      setLow(it.clientHeight < 200 + 402 * (Number(scale) || 1));
    };
    read();
    const sizes = new ResizeObserver(read);
    sizes.observe(it);
    const stop = watchTokens(read);
    return () => {
      sizes.disconnect();
      stop();
    };
  }, [tab]);
  return isLow;
}

/** In the header. It leads to the map, which is above each thread. */
function ToThreads({
  session,
  threads,
}: {
  session: string;
  threads: Threads;
}) {
  const doing = useThreads(session)?.doing;
  const { all } = countOf(threads);
  return (
    <span className="to-threads">
      <ButtonLink
        weight="quiet"
        data-slash="threads"
        title={all === 1 ? "1 thread" : `${all} threads`}
        href={placeOf.threads(session)}
        onClick={(event) => {
          if (openThreads(session, threads)) event.preventDefault();
        }}
      >
        <BranchIcon />
        <span>
          {all}
          <span className="to-threads-word">
            {all === 1 ? " thread" : " threads"}
          </span>
        </span>
        <Asking doing={doing} but={MAIN} />
      </ButtonLink>
    </span>
  );
}
