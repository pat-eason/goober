// A thread that is open: where it is, what it knows, what was said in it, and
// what can be done with it.

import type { Project, Session, Thread } from "@goober/protocol";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { Talk, type TalkProps } from "../chat/conversation.tsx";
import { useConversation, useShown } from "../chat/data/talk.ts";
import { Who } from "../context-meter/who.tsx";
import { beginning, SessionName, written } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { SavedText } from "../settings/parts/saved.tsx";
import { Icon, PencilIcon } from "../shell/icons.tsx";
import { Begins, useAuthor } from "./begins.tsx";
import { type Beginning, useBeginnings } from "./data/beginnings.ts";
import { rename, setParked } from "./data/threads.ts";
import {
  canBranch,
  chainOf,
  isOver,
  type Threads,
  targetOf,
} from "./data/tree.ts";
import { useLeadsTo } from "./leads-to.ts";
import { useOpen } from "./merge/endings.ts";
import { MergeForm } from "./merge/form.tsx";
import { LetGo } from "./merge/let-go.tsx";
import { BranchIcon, nameOfLine, nameOfThread, ThreadName } from "./names.tsx";
import { toLine } from "./open.ts";

export function ThreadView({
  session,
  project,
  threads,
  thread,
  isOpen,
  ...extras
}: {
  session: Session;
  project: Project;
  threads: Threads;
  thread: Thread;
  /** The session and its project are open. */
  isOpen: boolean;
} & Pick<TalkProps, "actions" | "says" | "made" | "below" | "turned">) {
  const { id, status } = thread;
  const chain = useMemo(() => chainOf(threads, id), [threads, id]);
  const beginnings = useBeginnings(chain);
  const answered = useMemo(
    () => new Set(beginnings.flatMap((each) => each?.answered ?? [])),
    [beginnings],
  );
  const [isEnding, setEnding] = useOpen(id);
  const section = useRef<HTMLElement>(null);
  const closeForm = () => {
    setEnding(false);
    // After the field, which takes the keyboard when it is back.
    requestAnimationFrame(() =>
      section.current
        ?.querySelector<HTMLElement>("[data-brings-back]")
        ?.focus(),
    );
  };
  const where = { session, threads, thread };
  const isEndingNow = isEnding && isOpen && !isOver(status);
  const closed = isEndingNow ? (
    <MergeForm key={id} {...where} close={closeForm} />
  ) : (
    whyClosed(thread, isOpen)
  );
  return (
    <section
      className="thread"
      aria-label={nameOfThread(threads, thread)}
      ref={section}
    >
      <Header
        key={id}
        session={session}
        threads={threads}
        thread={thread}
        chain={chain}
        beginning={beginnings.at(-1)}
        project={isOpen ? project.id : undefined}
      />
      <Talk
        {...extras}
        session={session}
        project={project}
        thread={id}
        name={nameOfThread(threads, thread)}
        begins={
          <Begins
            session={session}
            threads={threads}
            chain={chain}
            beginnings={beginnings}
          />
        }
        answered={answered}
        closed={closed}
        foot={
          isOver(status) || isEndingNow ? undefined : (
            <Actions
              {...where}
              project={project}
              isOpen={isOpen}
              bringBack={() => setEnding(true)}
            />
          )
        }
      />
    </section>
  );
}

/** What the thread is called, where it comes from, and what its agents know. */
function Header({
  session,
  threads,
  thread,
  chain,
  beginning,
  project,
}: {
  session: Session;
  threads: Threads;
  thread: Thread;
  chain: readonly Thread[];
  beginning: Beginning | undefined;
  /** Where a new session can begin. */
  project: string | undefined;
}) {
  const parent = chain.at(-2);
  return (
    <header className="thread-header">
      <Title threads={threads} thread={thread} />
      <p className="note">
        <Lead
          session={session}
          threads={threads}
          thread={thread}
          parent={parent}
          beginning={beginning}
        />
      </p>
      {/* Nobody is sent anything in a thread that is over. */}
      {!isOver(thread.status) && (
        <Who session={session} thread={thread.id} project={project} />
      )}
    </header>
  );
}

/** Above this many lines, those in the middle are only on the map. */
const MOST_ABOVE = 3;

export function Path({
  session,
  threads,
  thread,
}: {
  session: Session;
  threads: Threads;
  /** The one in whose tab this is. */
  thread: string;
}) {
  const chain = chainOf(threads, thread);
  const above = chain.slice(0, -1);
  const own = chain.at(-1);
  const to = nameOfLine(session, threads, above.at(-1));
  const left = above.length >= MOST_ABOVE ? above.length - 1 : 0;
  const link = (id: string | undefined) => ({
    href: placeOf.thread(session.id, id),
    onClick: toLine(session.id, id, thread),
  });
  return (
    <nav
      className="thread-path"
      aria-label={`Where ${own ? nameOfThread(threads, own) : "this thread"} is`}
    >
      <ButtonLink
        weight="quiet"
        {...link(above.at(-1)?.id)}
        aria-label={`Back to ${to}`}
        title={`Back to ${to}`}
      >
        <BackIcon />
      </ButtonLink>
      <ol>
        <li>
          <a {...link(undefined)}>
            <SessionName of={session} />
          </a>
        </li>
        {left > 0 && (
          <li className="soft">
            <span title={`${left} threads in between`}>
              and {left} threads in between
            </span>
          </li>
        )}
        {above.slice(left).map((each) => (
          <li key={each.id}>
            <a {...link(each.id)}>
              <ThreadName threads={threads} thread={each} />
            </a>
          </li>
        ))}
      </ol>
    </nav>
  );
}

function Title({ threads, thread }: { threads: Threads; thread: Thread }) {
  const [editing, setEditing] = useState(false);
  const pencil = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (editing) field.current?.querySelector("input")?.select();
  }, [editing]);
  const isGone = thread.title === "purged";
  const done = (back: boolean) => {
    setEditing(false);
    if (back) requestAnimationFrame(() => pencil.current?.focus());
  };
  if (editing)
    return (
      // biome-ignore lint/a11y/noStaticElementInteractions: for the field in it.
      <div
        ref={field}
        className="thread-title"
        onBlur={() => done(false)}
        onKeyDown={({ key, nativeEvent }) => {
          if (nativeEvent.isComposing) return;
          if (key === "Enter" || key === "Escape") done(true);
        }}
      >
        <SavedText
          label="What this thread is called"
          value={written(thread.title)}
          placeholder={
            beginning(thread) ||
            nameOfThread(threads, { ...thread, title: null })
          }
          save={(title) => rename(thread, title)}
        />
      </div>
    );
  return (
    <div className="thread-title">
      <BranchIcon />
      <h2>
        <ThreadName threads={threads} thread={thread} />
      </h2>
      <button
        ref={pencil}
        type="button"
        className="button button-quiet"
        data-slash="rename-thread"
        aria-label={isGone ? "Give this thread a new name" : "Rename"}
        title={isGone ? "Give this thread a new name" : "Rename"}
        onClick={() => setEditing(true)}
      >
        <PencilIcon />
      </button>
    </div>
  );
}

/** In a sentence or two: where it branched off, and what became of it. */
function Lead({
  session,
  threads,
  thread,
  parent,
  beginning,
}: {
  session: Session;
  threads: Threads;
  thread: Thread;
  parent: Thread | undefined;
  beginning: Beginning | undefined;
}): ReactNode {
  const authorOf = useAuthor();
  const { id, status, depth } = thread;
  if (status === "merged")
    return "This came back. You can still read all of it.";
  if (status === "handed_off")
    return "This went on in a session of its own. You can still read all of it.";
  if (status === "discarded")
    return "You let this go, and nothing from it went back. You can still read all of it.";
  const { into, over } = targetOf(threads, id);
  const line = nameOfLine(session, threads, parent);
  const message = beginning?.message;
  const from = message
    ? `Branched from ${authorOf(message)} in ${line}.`
    : `Branched from ${line}.`;
  const more = [
    over &&
      `${nameOfThread(threads, over)} ${ENDED[over.status]} since, so this will go to ${nameOfLine(session, threads, into)}.`,
    !canBranch(depth) &&
      `It is ${depth} levels deep, which is as deep as threads go, so none can branch from here.`,
  ].filter(Boolean);
  return (
    <>
      {/* What was said begins with this as well. See threads.css. */}
      <span className="thread-from">
        {from} It knows everything said up to there.
      </span>
      {more.length > 0 && ` ${more.join(" ")}`}
    </>
  );
}

const ENDED: Record<string, string> = {
  merged: "came back",
  handed_off: "went on in a session of its own",
  discarded: "was let go",
};

/** Shown in place of the field. Undefined while something can be said. */
function whyClosed(thread: Thread, isOpen: boolean): ReactNode {
  const { status } = thread;
  if (isOver(status))
    return (
      <div className="talk-closed">
        <p className="soft">
          {status === "merged" && "This thread came back, so it is over."}
          {status === "handed_off" &&
            "This thread went on in a session of its own, so it is over."}
          {status === "discarded" && "You let this thread go, so it is over."}{" "}
          Branch off again where it began to go on with it.
        </p>
      </div>
    );
  if (!isOpen)
    return (
      <div className="talk-closed">
        <p className="soft">
          The session is closed, so nothing new can be said here.
        </p>
      </div>
    );
  return status === "parked" ? <Parked thread={thread} /> : undefined;
}

function Parked({ thread }: { thread: Thread }) {
  const { busy, problem, run } = useAction();
  return (
    <div className="talk-closed">
      <p className="soft">
        This thread is parked. It stays as it is until you pick it up again.
      </p>
      <div className="buttons">
        <Button
          busy={busy}
          onClick={() => void run(() => setParked(thread, false))}
        >
          Pick it up
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

/** Below the field, or below what is in its place. */
function Actions({
  session,
  project,
  threads,
  thread,
  isOpen,
  bringBack,
}: {
  session: Session;
  project: Project;
  threads: Threads;
  thread: Thread;
  isOpen: boolean;
  bringBack: () => void;
}) {
  const { busy, problem, run } = useAction("Not parked.");
  const line = { session: session.id, thread: thread.id };
  // Without anything said there is nothing to bring back.
  const isEmpty = useShown(useConversation(line)).chunks.length === 0;
  const [asking, setAsking] = useState(false);
  const way = useLeadsTo();
  return (
    <div className="thread-actions">
      {isOpen && !isEmpty && (
        // Quiet, because it ends the thread. Sending is what people come for.
        <Button
          weight="quiet"
          data-brings-back=""
          data-slash="bring-back"
          onClick={bringBack}
        >
          Bring it back
        </Button>
      )}
      {way && isOpen && !isEmpty && thread.status === "open" && (
        <way.FromThread
          session={session}
          project={project}
          thread={thread.id}
        />
      )}
      {isOpen && thread.status === "open" && (
        <Button
          weight="quiet"
          busy={busy}
          data-slash="park"
          title="Put this aside. What is being written is written to its end."
          onClick={() => void run(() => setParked(thread, true))}
        >
          Park it
        </Button>
      )}
      <Button
        weight="quiet"
        data-lets-go=""
        data-slash="let-go"
        onClick={() => setAsking(true)}
      >
        Let it go
      </Button>
      {asking && (
        <LetGo
          session={session}
          threads={threads}
          thread={thread}
          close={() => setAsking(false)}
        />
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

const BackIcon = () => (
  <Icon>
    <path d="M9.500 4 5.500 8l4 4" />
  </Icon>
);
