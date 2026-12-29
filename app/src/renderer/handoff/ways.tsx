// The ways to the page: from the plan, from the top of a conversation, from a thread,
// and from one message. None of them starts anything. They lead to where the user reads
// what a coding tool would get.

import type { Message, Project, Session } from "@goober/protocol";
import { placeOf } from "../nav/places.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { useThreads } from "../threads/data/threads.ts";
import { isOver } from "../threads/data/tree.ts";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { openPlan } from "../workarea/plan/open.ts";
import type { HandoffStep } from "../workarea/plan/parts.ts";
import { showView } from "../workarea/plan/view.ts";
import { useAtWork } from "./data/asked.ts";
import {
  beginWith,
  beginWithThread,
  briefs,
  handoffOf,
  takeDocument,
} from "./data/handoffs.ts";
import { useSends, waitingIn } from "./data/sends.ts";
import { useKnownTools } from "./tools.ts";
import {
  BEFORE,
  FROM_MESSAGE,
  HAND_OFF,
  HAND_OFF_AGAIN,
  HAND_OFF_THIS,
  handOffTo,
  instead,
  toTool,
} from "./words.ts";
import "./handoff.css";

/** The one of the tab that it ends in. */
const HandoffIcon = () => <KindIcon kind="coding_run" />;

/** If the last build has started, the page is about the next one from here on. */
const begin = (session: string) => handoffOf(session).leave();

/**
 * Whether handing it off is what comes next in this plan. It isn't while a tool is at
 * work on it. Undefined until that is known, so that no button changes its color.
 */
function useIsNext(session: string): boolean | undefined {
  const atWork = useAtWork(session);
  return atWork && atWork.length === 0;
}

/** One at a time. The top of the plan says what waits, and leads there. */
const useIsWaiting = (session: string): boolean =>
  waitingIn(useSends(session)) !== undefined;

/** At the top of the plan. The other tool is there as well, if it can be used. */
export const FromPlan: HandoffStep["Action"] = ({
  session,
  project,
  isMain,
  go,
}) => {
  const { tool, other } = useKnownTools(project);
  const isNext = useIsNext(session.id);
  if (useIsWaiting(session.id)) return null;
  return (
    <div className="handoff-way">
      <Button
        weight={isMain && isNext ? "main" : "second"}
        onClick={() => {
          begin(session.id);
          go();
        }}
      >
        <HandoffIcon />
        {isNext === false ? HAND_OFF_AGAIN : handOffTo(tool)}
      </Button>
      <p className="note">
        {BEFORE}{" "}
        {other !== undefined && (
          <button
            type="button"
            className="plan-link"
            onClick={() => {
              begin(session.id);
              briefs.change(session.id, { tool: other });
              go();
            }}
          >
            {instead(other)}
          </button>
        )}
      </p>
    </div>
  );
};

/**
 * At a plan document, beside "Edit", where it stays however far down somebody reads.
 * Pressing it is what chooses this document: nothing else does that.
 */
export const OfDocument: NonNullable<HandoffStep["OfDocument"]> = ({
  document,
  session: { id },
  project,
}) => {
  const { tool } = useKnownTools(project);
  const isNext = useIsNext(id);
  const isAgain = isNext === false;
  if (useIsWaiting(id)) return null;
  return (
    <Button
      weight={isNext ? "main" : "second"}
      aria-label={
        isAgain
          ? HAND_OFF_AGAIN
          : `${HAND_OFF} ${HAND_OFF_THIS} ${toTool(tool)}`
      }
      title={BEFORE}
      onClick={() => {
        begin(id);
        takeDocument(id, document.id);
        showView(id, "handoff");
      }}
    >
      <HandoffIcon />
      {isAgain ? (
        HAND_OFF_AGAIN
      ) : (
        <span>
          {HAND_OFF}
          <span className="handoff-this"> {HAND_OFF_THIS}</span>
          <span className="handoff-to-whom"> {toTool(tool)}</span>
        </span>
      )}
    </Button>
  );
};

/** So many agents need the room of a narrow header themselves. */
const CROWD = 3;

/**
 * At the top of a conversation, after its plan and its threads: this is where it
 * leads. A narrow one has no room for the name of the tool.
 */
export function FromConversation({
  session: { id, agents },
  project,
}: {
  session: Session;
  project: Project;
}) {
  const { tool } = useKnownTools(project);
  const label = handOffTo(tool);
  return (
    <span
      className="handoff-from-top"
      data-crowded={agents.length >= CROWD || undefined}
    >
      <ButtonLink
        data-slash="handoff"
        title={`${label}. ${BEFORE}`}
        aria-label={label}
        href={placeOf.plan(id)}
        onClick={(event) => {
          event.preventDefault();
          begin(id);
          openPlan(id, "handoff");
        }}
      >
        <HandoffIcon />
        <span className="handoff-word">
          {HAND_OFF}
          <span className="handoff-to"> {toTool(tool)}</span>
        </span>
      </ButtonLink>
    </span>
  );
}

/** In a sentence: the same way, by the name and the mark that it has at the top. */
export const InWords = ({ session }: { session: string }) => (
  <a
    href={placeOf.plan(session)}
    title={BEFORE}
    onClick={(event) => {
      event.preventDefault();
      begin(session);
      openPlan(session, "handoff");
    }}
  >
    <HandoffIcon />
    {HAND_OFF}
  </a>
);

/**
 * In a thread. It has no plan of its own, so this leads to the one of its session,
 * with what was said last in the thread.
 */
export function FromThread({
  session: { id },
  project,
  thread,
}: {
  session: Session;
  project: Project;
  thread: string;
}) {
  const { tool } = useKnownTools(project);
  const label = handOffTo(tool);
  const { busy, problem, run } = useAction();
  const go = async () => {
    await beginWithThread(id, thread);
    begin(id);
    openPlan(id, "handoff");
  };
  return (
    <>
      <Button
        weight="quiet"
        busy={busy}
        data-slash="handoff"
        // Beside the others there is no room for the name of the tool.
        aria-label={label}
        title={`${label}. ${BEFORE}`}
        onClick={() => void run(go)}
      >
        {HAND_OFF}
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

/** Beside the other buttons of a message. */
export function FromMessage({ message }: { message: Message }) {
  const { session_id: session, thread_id: thread, state, body, note } = message;
  const from = useThreads(session)?.threads.get(thread ?? "");
  const isSaid =
    note === null && state === "complete" && body !== null && body !== "purged";
  // Nothing is handed off from a thread that is over.
  if (!isSaid || (thread !== null && (!from || isOver(from.status))))
    return null;
  return (
    <Button
      weight="quiet"
      aria-label={FROM_MESSAGE}
      title={FROM_MESSAGE}
      onClick={() => {
        begin(session);
        beginWith(message);
        openPlan(session, "handoff");
      }}
    >
      <HandoffIcon />
    </Button>
  );
}
