// The bar at the end of the page: how it stands, and the one thing to do next. It
// is always in view and always in the same place. When something is in the way it
// says so here, beside the button that the user has just pressed, and nothing that
// they read moves for it.

import type {
  CodingRun,
  HandoffFolder,
  Project,
  ReviewReason,
  Session,
} from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { marked, plainSession } from "../identifiers/names.tsx";
import { setSessionState, useOne } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import { Button, ButtonLink, useAction } from "../settings/parts/parts.tsx";
import { useEngineStatus } from "../shell/engine.ts";
import { goesOn as isAtWork, useRuns } from "../workarea/data/runs.ts";
import { useTitleOfRun } from "../workarea/kinds/coding-run.tsx";
import { changesBetween, tasksBetween } from "./changes.ts";
import { type CheckState, isAllSeen } from "./data/check.ts";
import { contentOf, type HandoffState, isAboutTasks } from "./data/handoff.ts";
import { type Offer, offerOf } from "./offer.ts";
import { NO_TOOL, refusalOf, type Way } from "./refusals.ts";
import { readOn, readOnWithSpace } from "./seen.ts";
import { sendToOpen, showRun, startShown } from "./start.ts";
import { StartButton } from "./start-button.tsx";
import type { ToolChoice } from "./tools.ts";
import {
  AFTER,
  asking,
  BAR,
  confirmedBefore,
  NEWS,
  NOT_SENT,
  nameOfFolder,
  notTold,
  OPEN,
  onBranch,
  READ_ON,
  RUNNING,
  STARTS_IN,
  sentAt,
  show,
  start,
  startedAt,
  starting,
  TASKS,
  take,
  WAITING,
  workingSince,
} from "./words.ts";

/** What the page does for the ways on that are not somewhere else. */
export interface Doing {
  edit: () => void;
  look: () => void;
  takeTool: (tool: string) => void;
  withoutThread: () => void;
  editDocument: () => void;
  withoutDocument: () => void;
  /** Go back to the open tasks. */
  check: () => void;
  confirm: () => void;
  withoutTasks: () => void;
}

export interface BarProps {
  session: Session;
  project: Project;
  state: HandoffState;
  check: CheckState;
  choice: ToolChoice;
  /** The tool that the tasks were confirmed for, before this one was chosen. */
  confirmedFor: string | undefined;
  /** The user is in the field. `done` says what they have written. */
  writing: { isEmpty: boolean; done: () => void } | undefined;
  /** Another text is about to come, and this is what there is to say meanwhile. */
  waits: string | undefined;
  /** All of the text was on the screen, or was confirmed before. */
  isRead: boolean;
  /** It waited for a tool that was at work, and came back. */
  returned: { reason: ReviewReason | null } | undefined;
  doing: Doing;
}

/** When a wait needs a word about it. */
const SLOW = 4_000;

export const Bar = (props: BarProps) => (
  <BarBox>
    <Inside {...props} />
  </BarBox>
);

/**
 * What is in the bar changes with a click on it. Whoever had the keyboard on a
 * button that is gone goes on at the words that came with that, and the next Tab
 * leads to the new button.
 */
export function BarBox({ children }: { children: ReactNode }) {
  const box = useRef<HTMLElement>(null);
  const last = useRef<Element>(null);
  useLayoutEffect(() => {
    const isGone = last.current !== null && !last.current.isConnected;
    if (!isGone) return;
    last.current = null;
    if (document.activeElement === document.body)
      box.current?.querySelector<HTMLElement>(".handoff-says")?.focus();
  });
  return (
    <section
      ref={box}
      className="handoff-bar"
      aria-label={BAR.label}
      onFocus={({ target }) => {
        last.current = target;
      }}
      onBlur={({ target }) => {
        if (target.isConnected) last.current = null;
      }}
    >
      {children}
    </section>
  );
}

function Inside(props: BarProps) {
  const { state, writing } = props;
  const { stage } = state;
  if (stage.is === "started") return <Started {...props} />;
  if (writing !== undefined)
    return (
      <>
        <Says title={BAR.writing}>
          <p>{BAR.written}</p>
        </Says>
        <Does>
          <Button weight="main" busy={writing.isEmpty} onClick={writing.done}>
            {BAR.done}
          </Button>
        </Does>
      </>
    );
  if (stage.is === "refused") return <Refused {...props} code={stage.code} />;
  if (stage.is === "open_tasks")
    // Nobody should read and confirm all of them first, to be told then.
    return props.choice.isNone ? (
      <Refused {...props} code="coding_tool_not_found" />
    ) : (
      <Confirming {...props} />
    );
  const { running, open } = state.shown ?? {};
  if (stage.is === "ready" && running && !open)
    return <AlreadyRunning run={running.run} here={props.session.id} />;
  if (props.waits !== undefined)
    return (
      <Says title={BAR.waits}>
        <p>{props.waits}</p>
      </Says>
    );
  return <ToStart {...props} />;
}

export function Says({
  id,
  title,
  isNews = false,
  children,
}: {
  id?: string;
  title: ReactNode;
  /** Something has just gone another way than the user wanted. */
  isNews?: boolean;
  children?: ReactNode;
}) {
  return (
    <div
      className="handoff-says"
      id={id}
      role="status"
      tabIndex={-1}
      data-news={isNews || undefined}
    >
      <p className="handoff-title">{title}</p>
      {children}
    </div>
  );
}

export const Does = ({ children }: { children: ReactNode }) => (
  <div className="handoff-does">{children}</div>
);

// The start ---------------------------------------------------------------------

/**
 * Everything until the tool runs. Its text says that the user has read it, so until
 * all of it was on the screen the button leads on, and there is no Start. Neither is
 * there one to send it to a tool that is open.
 */
function ToStart({ session, state, choice, isRead, returned }: BarProps) {
  const id = useId();
  const { stage, shown } = state;
  const { problem, run } = useAction();
  const isReady = stage.is === "ready" && shown !== undefined;
  const offer = useOffer(state, choice);
  const openRun = shown?.open?.run;
  const words = useWords(state, choice, offer);
  // What is different is known with the next preview. What came of a click is not
  // to wait for that.
  const isKnown = isReady || state.news?.is !== "changed";
  const different = isKnown ? newsOf(state, choice) : undefined;
  const news =
    different ??
    (returned && {
      title: WAITING.returned,
      words: [WAITING.why(choice.tool, returned.reason)],
    });
  // What it can lead to. A tool that asks something gets nothing.
  const canGo = offer === undefined || offer.another || Boolean(offer.send);
  const leadsOn = isReady && !isRead && canGo;
  // How it stands with a tool that is open has to be there beside what is different.
  const says = different === undefined || !isReady || offer !== undefined;
  const buttons = {
    what: isReady
      ? `${contentOf(shown)} ${shown.open?.run.id} ${shown.open?.how}`
      : "",
    off: !isReady,
    describedBy: id,
  };
  const anew = (
    <StartButton
      {...buttons}
      weight={offer ? "quiet" : "main"}
      press={() => void run(() => startShown(session.id))}
      tooEarly={() => announce(BAR.early)}
    >
      {offer ? OPEN.another : start(choice.tool)}
    </StartButton>
  );
  const isSending =
    (stage.is === "starting" || stage.is === "lost") && stage.isSend;
  const title = isReady || isSending ? offer?.title : undefined;
  return (
    <>
      <Says
        id={id}
        title={news?.title ?? title ?? BAR.waits}
        isNews={news !== undefined || problem !== undefined}
      >
        {news?.words.map((each) => (
          <p key={each}>{each}</p>
        ))}
        {problem !== undefined && <p>{problem}</p>}
        {(says || leadsOn) && (
          <p>
            {says && news && title} {says && words} {leadsOn && BAR.below}
          </p>
        )}
      </Says>
      <Does>
        {offer?.show && openRun && (
          <Button onClick={() => void showRun(openRun)}>
            {show(openRun.tool)}
          </Button>
        )}
        {leadsOn && <ReadOn describedBy={id} />}
        {!leadsOn && (offer === undefined || offer.another) && anew}
        {!leadsOn && offer?.send && (
          <StartButton
            {...buttons}
            press={() => void run(() => sendToOpen(session.id))}
            tooEarly={() => announce(OPEN.early)}
          >
            {offer.send}
          </StartButton>
        )}
      </Does>
    </>
  );
}

/** The tool that is open there, for as long as the page is about the text. */
function useOffer(
  { stage, shown }: HandoffState,
  { tool }: ToolChoice,
): Offer | undefined {
  const title = useTitleOfRun(shown?.open?.run.id ?? null);
  // What comes of the click on Start has nothing to do with it.
  const isStart = stage.is === "starting" || stage.is === "lost";
  if (shown?.tool.id !== tool || (isStart && !stage.isSend)) return undefined;
  return offerOf(shown, title, Date.now());
}

/** In the place of the button that it leads to. */
function ReadOn({ describedBy }: { describedBy: string }) {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (button.current) return readOnWithSpace(button.current);
  }, []);
  return (
    <Button
      ref={button}
      aria-describedby={describedBy}
      aria-keyshortcuts="Space"
      onClick={({ currentTarget }) => readOn(currentTarget)}
    >
      {READ_ON}
    </Button>
  );
}

/** What is going on, or where it would start. */
function useWords(
  { stage, shown }: HandoffState,
  { tool }: ToolChoice,
  offer: Offer | undefined,
) {
  const isSlow = useIsSlow(stage.is === "asking" || stage.is === "idle");
  const isConnected = useEngineStatus().state === "connected";
  if (stage.is === "starting")
    return stage.isSend ? NOT_SENT.sending(tool) : starting(tool);
  if (stage.is === "lost") return stage.isSend ? NOT_SENT.finding : BAR.lost;
  if (stage.is === "ready" && offer) return offer.words.join(" ");
  if (stage.is === "ready" && shown !== undefined)
    return <StartsIn folder={shown.folder} />;
  return isConnected ? asking(tool, isSlow) : BAR.noEngine;
}

/**
 * With the end of the path, which is what people call a folder by. Two of them can
 * end in the same word, so the rest is in the tooltip, and is read out as well.
 */
function StartsIn({ folder }: { folder: HandoffFolder }) {
  const path = marked(folder.path);
  return (
    <>
      {STARTS_IN}{" "}
      <span className="handoff-folder" title={path}>
        <bdi>{nameOfFolder(folder)}</bdi>
        <span className="unseen"> ({path})</span>
      </span>
      {onBranch(folder)}
    </>
  );
}

function newsOf(
  { news, shown }: HandoffState,
  { tool, other }: ToolChoice,
): { title: string; words: string[] } | undefined {
  if (news === undefined || shown === undefined) return undefined;
  const nothing = news.isSend ? NOT_SENT.nothing : NEWS.nothing;
  const title = news.tried ? nothing : NEWS.different;
  switch (news.is) {
    case "changed": {
      const words = changesBetween(news.before, shown, news.parts);
      if (news.before.text !== shown.text) words.push(NEWS.again);
      return { title, words };
    }
    case "failed":
      return { title, words: [refusalOf(news.code, { tool, other }).words] };
    case "lost":
      return { title, words: [news.isSend ? NOT_SENT.lost : NEWS.lost] };
    // The tasks are what is on the page then. See `Confirming`.
    case "added":
      return undefined;
  }
}

function useIsSlow(isWaiting: boolean): boolean {
  const [isSlow, setSlow] = useState(false);
  useEffect(() => {
    setSlow(false);
    if (!isWaiting) return;
    const timer = setTimeout(() => setSlow(true), SLOW);
    return () => clearTimeout(timer);
  }, [isWaiting]);
  return isSlow;
}

// The tasks ------------------------------------------------------------------------

/** The plan has open tasks, and nobody has said yet what is to be with them. */
function Confirming({
  state,
  check,
  choice,
  confirmedFor: before,
  doing,
}: BarProps) {
  const id = useId();
  const { stage, news } = state;
  const open = stage.is === "open_tasks" ? stage.open.length : 0;
  // The page was about the text a moment ago.
  const added =
    news?.is === "added" && news.tasks > 0 && NEWS.added(news.tasks);
  const { review, busy, code, news: later } = check;
  const tried =
    (later?.is === "too_late" && TASKS.notConfirmed) ||
    (news?.tried === true && NEWS.nothing);
  const count = review?.tasks.length ?? 0;
  const out = review?.left_out.length ?? 0;
  const isSeen = isAllSeen(check);
  const different = later && review ? tasksBetween(later.before, review) : [];
  const isOther = different.length > 0;
  /** A start failed for a reason of its own, and the yes to the tasks went with it. */
  const reason =
    news?.is === "failed" && isAboutTasks(news.code)
      ? undefined
      : newsOf(state, choice)?.words;
  const canConfirm = count > 0 && review?.problem === null && isSeen && !busy;
  const why = count > 0 ? review?.problem : undefined;
  const words = () => {
    if (code !== undefined) return refusalOf(code, choice).words;
    if (review !== undefined && count === 0) return TASKS.allOut;
    if (why === "handoff_too_large") return TASKS.tooLarge;
    if (why) return refusalOf(why, choice).words;
    if (isOther) return isSeen ? TASKS.words(open) : TASKS.readNew;
    if (later && later.is !== "meanwhile") return TASKS.sameAgain(count);
    if (before !== undefined && before !== choice.tool)
      return confirmedBefore(before, choice.tool, open);
    return out > 0 ? TASKS.someOut(out) : TASKS.words(open);
  };
  const leadsOn = review !== undefined && count > 0 && !why && !isSeen;
  return (
    <>
      <Says
        id={id}
        title={
          tried || (isOther && NEWS.different) || added || TASKS.title(open)
        }
        isNews={code !== undefined || Boolean(why || tried || isOther || added)}
      >
        {[...(reason ?? []), ...different].map((each) => (
          <p key={each}>{each}</p>
        ))}
        <p>
          {tried && !isOther && added} {words()}
        </p>
      </Says>
      <Does>
        <Button weight="quiet" onClick={doing.withoutTasks}>
          {TASKS.without(open)}
        </Button>
        {leadsOn && <ReadOn describedBy={id} />}
        {!leadsOn && (review === undefined || count > 0) && (
          <StartButton
            what={review?.review_id ?? ""}
            off={!canConfirm}
            describedBy={id}
            press={doing.confirm}
            tooEarly={() => announce(TASKS.early)}
          >
            {TASKS.confirm(count || open)}
          </StartButton>
        )}
      </Does>
    </>
  );
}

// What is in the way -----------------------------------------------------------------

/** There is no "Look again": the engine tells when that one ends. */
function AlreadyRunning({ run, here }: { run: CodingRun; here: string }) {
  const { session_id: id } = run;
  const session = useOne("sessions", id ?? "");
  // Most are started from no session: from the project, or in one of its tabs.
  const from =
    id === null || id === here
      ? undefined
      : plainSession(session, RUNNING.gone);
  return (
    <>
      <Says title={RUNNING.title(run.tool)} isNews>
        <p>
          {workingSince(run, from, Date.now())} {RUNNING.one}
        </p>
      </Says>
      <Does>
        <Button onClick={() => void showRun(run)}>{show(run.tool)}</Button>
      </Does>
    </>
  );
}

/** These lead away from here, so there is a button for when that is done. */
const ELSEWHERE: ReadonlySet<Way> = new Set([
  "tools",
  "project",
  "project_settings",
]);

function Refused(props: BarProps & { code: string }) {
  const { code, state, choice } = props;
  const isAboutTool = code.startsWith("coding_tool_");
  const { words, way } =
    isAboutTool && choice.isNone ? NO_TOOL : refusalOf(code, choice);
  return (
    <>
      <Says
        title={state.news?.tried === true ? NEWS.nothing : BAR.cannot}
        isNews
      >
        <p>{words}</p>
      </Says>
      <Does>
        {ELSEWHERE.has(way) && (
          <Button weight="quiet" onClick={props.doing.look}>
            {BAR.look}
          </Button>
        )}
        <WayOn {...props} way={way} />
      </Does>
    </>
  );
}

function WayOn({
  way,
  session,
  project,
  choice: { other, isNone },
  doing,
}: BarProps & { way: Way }) {
  const { busy, run } = useAction();
  const again = <Button onClick={doing.look}>{BAR.look}</Button>;
  switch (way) {
    case "edit":
      return <Button onClick={doing.edit}>{BAR.edit}</Button>;
    case "other_tool":
      return other === undefined ? (
        again
      ) : (
        <Button onClick={() => doing.takeTool(other)}>{take(other)}</Button>
      );
    case "tools":
      return (
        <ButtonLink href={placeOf.tools}>
          {isNone ? BAR.getTool : BAR.tools}
        </ButtonLink>
      );
    case "project":
      return (
        <ButtonLink href={placeOf.projectPage(project.id)}>
          {BAR.project}
        </ButtonLink>
      );
    case "project_settings":
      return (
        <ButtonLink href={placeOf.projectSettings(project.id)}>
          {BAR.projectSettings}
        </ButtonLink>
      );
    case "open_session":
      return (
        <Button
          busy={busy}
          onClick={() => void run(() => setSessionState(session.id, "open"))}
        >
          {BAR.openSession}
        </Button>
      );
    case "without_thread":
      return <Button onClick={doing.withoutThread}>{BAR.withoutThread}</Button>;
    case "edit_document":
      return <Button onClick={doing.editDocument}>{BAR.editDocument}</Button>;
    case "without_document":
      return (
        <Button onClick={doing.withoutDocument}>{BAR.withoutDocument}</Button>
      );
    case "check":
      return <Button onClick={doing.check}>{BAR.check}</Button>;
    case "look":
      return again;
  }
}

// After the start ----------------------------------------------------------------------

function Started({ state: { stage } }: BarProps) {
  const runs = useRuns();
  if (stage.is !== "started") return null;
  const { since } = stage;
  // As it is now. The page can be looked at long after the start.
  const run = runs.get(stage.run.id) ?? stage.run;
  const later = [...(since?.decided ?? []), ...(since?.open ?? [])];
  return (
    <>
      <Says
        title={
          stage.sentAt === undefined
            ? startedAt(run, Date.now())
            : sentAt(stage.sentAt, Date.now())
        }
      >
        {later.length > 0 && (
          <p>
            {notTold(
              run.tool,
              later.map(({ question }) => marked(question)),
            )}
          </p>
        )}
        <p>{isAtWork(run) ? AFTER.works : AFTER.ended}</p>
      </Says>
      <Does>
        <Button onClick={() => void showRun(run)}>{show(run.tool)}</Button>
      </Does>
    </>
  );
}
