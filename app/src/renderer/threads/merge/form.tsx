// How a thread comes back: a form in the place of its field, so that what was
// said stays above it. It says where the result goes and what stays behind, and
// nothing happens until its main button.

import type {
  DraftKind,
  MergeMode,
  MergePreview,
  Session,
  Thread,
} from "@goober/protocol";
import {
  type MouseEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
} from "react";
import { Amount } from "../../chat/cost.tsx";
import { put as putMessage } from "../../chat/data/talk.ts";
import { Skeleton } from "../../chat/thinking.tsx";
import { beginning, plainName } from "../../identifiers/names.tsx";
import { explainAside, explainCode } from "../../nav/data/problems.ts";
import { useAll, useOne } from "../../nav/data/workspace.ts";
import { goTo, placeOf } from "../../nav/places.ts";
import { announce } from "../../settings/parts/messages.ts";
import { Button, Problem, TextField } from "../../settings/parts/parts.tsx";
import { parts } from "../../shell/hidden.ts";
import { ofMerge } from "../../tasks/data/ended.ts";
import { useTaskCounts } from "../../tasks/deleted.tsx";
import { put } from "../data/threads.ts";
import type { Threads } from "../data/tree.ts";
import { nameOfLine, nameOfThread } from "../names.tsx";
import { openMessage } from "../open.ts";
import type { Ending, State, Written } from "./ending.ts";
import { useEnding } from "./endings.ts";

const MODES: readonly [MergeMode, string][] = [
  ["recap", "Recap"],
  ["full", "Everything"],
  ["handoff", "New session"],
];
const names = new Intl.ListFormat("en");
const count = new Intl.NumberFormat("en");

const several = (number: number, what: string): string =>
  `${count.format(number)} ${what}${number === 1 ? "" : "s"}`;

/** What the form needs to call things by their names. */
interface Where {
  session: Session;
  threads: Threads;
  thread: Thread;
}

export function MergeForm({
  close,
  ...where
}: Where & {
  /** Not yet. What was written stays. */
  close: () => void;
}) {
  const { session, threads, thread } = where;
  const { ending, state } = useEnding(thread);
  const { mode, look, isOutdated, isLooking, isEnding, error } = state;
  // Nothing becomes of them, so nobody has to wait until that is known.
  const { counts } = useTaskCounts("thread", thread.id, session.id);
  const heading = useId();
  const form = useRef<HTMLElement>(null);
  useEffect(() => {
    ending.open();
    // The way it comes back is the first thing to choose.
    form.current?.querySelector<HTMLElement>("input:checked")?.focus();
  }, [ending]);

  // What is new is at its top.
  // biome-ignore lint/correctness/useExhaustiveDependencies: with each look.
  useEffect(() => {
    form.current?.scrollIntoView({ block: "start" });
  }, [look?.seq, isOutdated]);
  // What went wrong is at its end, and says what helps.
  useEffect(() => {
    if (error === undefined) return;
    const problem = form.current?.querySelector(":scope > .problem");
    problem?.scrollIntoView({ block: "nearest" });
  }, [error]);

  const preview = look?.preview;
  const writer = useOne("agents", preview?.draft?.agent_id ?? "");
  const to = nameOfLine(session, threads, known(threads, preview?.into));
  const kind = mode === "full" ? undefined : mode;
  const written = kind && state[kind];
  /** What was pressed can be gone, and the keyboard with it. */
  const hold = () =>
    requestAnimationFrame(() => {
      if (document.activeElement === document.body) form.current?.focus();
    });
  const confirm = async ({ detail }: MouseEvent) => {
    // The second half of a double click has not seen what came of the first.
    if (detail > 1) return;
    const done = await ending.confirm();
    if (!done) return hold();
    const { seq } = done;
    const { message } = done.value;
    put({ seq, value: done.value.thread });
    if (message.session_id === session.id) {
      announce(`It came back to ${to}.`);
      const line = {
        session: session.id,
        thread: message.thread_id ?? undefined,
      };
      putMessage(line, { seq, value: message });
      openMessage(message, thread.id);
    } else {
      announce("A new session, which starts with your note.");
      goTo(placeOf.session(message.session_id));
    }
  };
  const isReady =
    preview !== undefined &&
    preview.busy === null &&
    (written === undefined ||
      (written.text.trim() !== "" && written.draft?.isOld !== true));

  return (
    <section
      ref={form}
      className="ending"
      tabIndex={-1}
      aria-labelledby={heading}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.stopPropagation();
        close();
      }}
    >
      <h3 id={heading}>
        {mode === "handoff"
          ? "Go on in a session of its own"
          : `Bring it back to ${preview ? to : "where it began"}`}
      </h3>
      <News {...where} state={state} />
      <fieldset className="plain modes">
        <legend className="unseen">What comes back</legend>
        {MODES.map(([each, label]) => (
          <label key={each}>
            <input
              type="radio"
              name={heading}
              checked={mode === each}
              onChange={() => ending.choose(each)}
            />
            {label}
          </label>
        ))}
      </fieldset>
      {preview && (
        <>
          {/* Before the text, or it could be out of sight. */}
          <Facts
            {...where}
            preview={preview}
            to={to}
            tasks={counts && ofMerge(counts, mode)}
          />
          {mode === "handoff" && (
            <TextField
              label="What the new session is about"
              value={state.title}
              placeholder="Untitled session"
              onText={(title) => ending.call(title)}
            />
          )}
          {kind && written && (
            <Writing
              kind={kind}
              written={written}
              ending={ending}
              state={state}
              preview={preview}
              hold={hold}
            />
          )}
          <p className="note">{about(mode, preview, to)}</p>
        </>
      )}
      {!preview && !error && <p className="soft">Looking where this goes.</p>}
      {error !== undefined && (
        <Problem>{said(error, plainName(writer?.name, "An agent"))}</Problem>
      )}
      <div className="buttons">
        {isOutdated || !preview ? (
          <Button
            key="look"
            weight="main"
            busy={isLooking}
            onClick={() => void ending.look().then(hold)}
          >
            Look again
          </Button>
        ) : (
          <Button
            // Another look is another question, and needs a click of its own.
            key={look?.seq}
            weight="main"
            busy={isEnding}
            disabled={!isReady}
            onClick={(event) => void confirm(event)}
          >
            {mode === "recap" && "Bring back the recap"}
            {mode === "full" && "Bring back everything"}
            {mode === "handoff" && "Start the new session"}
          </Button>
        )}
        <Button weight="quiet" onClick={close}>
          Not yet
        </Button>
      </div>
    </section>
  );
}

/** As the app knows it now. Its title can be another one since the preview. */
const known = (threads: Threads, thread: Thread | null | undefined) =>
  thread ? (threads.get(thread.id) ?? thread) : undefined;

/** An error, or the problem that a provider had. `agent` was to write it. */
const said = (error: unknown, agent: string): string =>
  typeof error === "object" && error !== null && !(error instanceof Error)
    ? explainCode(String((error as { code?: string }).code))
    : explainAside(error, agent, "write it yourself");

function about(mode: MergeMode, preview: MergePreview, to: string): string {
  const { messages, tokens } = preview;
  switch (mode) {
    case "recap":
      return "Adds this text and nothing else. All that was said stays in the thread.";
    case "full":
      return `Adds ${messages === 1 ? "the one message" : `all ${several(messages, "message")}`} of this thread to ${to}. Every agent there reads them with each reply from then on, which is about ${several(tokens, "token")} more.`;
    case "handoff":
      return `Leaves ${to} alone. The new session has the same agents, and starts with this note. They know nothing else of what was said here.`;
  }
}

/** A recap or a note, written by the user or by an agent for them. */
function Writing({
  kind,
  written: { text, draft, before },
  ending,
  state: { drafting, isDearer, isOutdated },
  preview,
  hold,
}: {
  kind: DraftKind;
  written: Written;
  ending: Ending;
  state: State;
  preview: MergePreview;
  hold: () => void;
}) {
  const agents = useAll("agents");
  const nameOf = (id: string) => plainName(agents.get(id)?.name, "An agent");
  const price = preview.draft?.[`${kind}_micro_usd`];
  const isBusy = drafting !== undefined;
  const hidden = hiddenIn(text);
  const write = (label: ReactNode) =>
    preview.draft &&
    preview.busy === null &&
    !isOutdated && (
      <Button
        // At another price it is another question.
        key={preview.draft.on_plan ? "plan" : price}
        busy={isBusy}
        onClick={({ detail }) => {
          if (detail <= 1) void ending.draft(kind).then(hold);
        }}
      >
        <span>{isBusy ? "Being written" : label}</span>
      </Button>
    );
  const cost =
    price === undefined ? null : preview.draft?.on_plan ? (
      " (one request to your plan)"
    ) : price === null ? (
      ". Goober doesn't know what it costs"
    ) : (
      <>
        {" "}
        (<Amount micro={price} isMost /> at most)
      </>
    );
  return (
    <>
      {/* Why it cannot go yet, so it is where everybody looks first. */}
      {draft?.isOld && (
        <div className="notice" data-old>
          <p>
            This was written before the thread changed. It can miss something,
            or repeat what was deleted since. Read it again.
          </p>
          <div className="buttons">
            <Button
              onClick={() => {
                ending.adopt(kind);
                hold();
              }}
            >
              Use it as it is
            </Button>
            {write(<>Have it written again{cost}</>)}
          </div>
        </div>
      )}
      <div className="draft-field">
        <TextField
          label={
            draft
              ? `${nameOf(draft.agent)} wrote this. Change what you want before it goes.`
              : kind === "recap"
                ? "What comes back"
                : "What the new session starts with"
          }
          value={text}
          lines={5}
          aria-busy={isBusy || undefined}
          onText={(text) => ending.write(kind, text)}
        />
        {isBusy && text.trim() === "" && <Skeleton />}
      </div>
      {hidden.length > 0 && (
        <div className="notice">
          <p>
            There are characters in it that nobody sees, or that reorder text:{" "}
            {hidden.join(", ")}.
          </p>
          <Button
            onClick={() => {
              ending.write(kind, withoutHidden(text));
              hold();
            }}
          >
            Take them out
          </Button>
        </div>
      )}
      {draft && !draft.isWhole && (
        <p className="note">
          It broke off
          {draft.problem ? `. ${explainCode(draft.problem.code)}` : " early."}{" "}
          Nothing more comes.
        </p>
      )}
      {!draft?.isOld && (
        <div className="buttons">
          {write(
            draft ? (
              <>Write it again{cost}</>
            ) : (
              <>
                Let {nameOf(preview.draft?.agent_id ?? "")} write it{cost}
              </>
            ),
          )}
          {before !== undefined && (
            <Button
              weight="quiet"
              onClick={() => {
                ending.restore(kind);
                hold();
              }}
            >
              Back to what I wrote
            </Button>
          )}
        </div>
      )}
      {isDearer && (
        <p className="note" role="status">
          By now this can cost more than you were shown, so nothing was sent.
          This is the new price.
        </p>
      )}
      {!preview.draft && (
        <p className="note">
          No agent of this session can write it, because all are archived.
        </p>
      )}
    </>
  );
}

const hiddenIn = (text: string): string[] => [
  ...new Set(
    parts(text).flatMap((part) =>
      typeof part === "string" ? [] : [part.hidden],
    ),
  ),
];
const withoutHidden = (text: string): string =>
  parts(text)
    .filter((part) => typeof part === "string")
    .join("");

/**
 * What the user has to know before a thread ends, however it does: the way it
 * takes, what stays behind and what is lost.
 */
export function Facts({
  session,
  threads,
  thread,
  preview,
  to,
  tasks,
}: Where & {
  preview: MergePreview;
  to: string;
  /** What becomes of the tasks from it, if there are any. */
  tasks: string | undefined;
}) {
  const { rerouted, open_children, waiting, busy } = preview;
  const parent = threads.get(thread.parent_thread_id ?? "");
  const left = open_children.map((each) => {
    const it = known(threads, each) ?? each;
    const name = nameOfThread(threads, it);
    // What was said in it is quoted already.
    return beginning(it) === "" ? `“${name}”` : name;
  });
  const lines = [
    rerouted &&
      parent &&
      `${nameOfThread(threads, parent)}, where this began, is over. So it goes to ${to}.`,
    left.length > 0 &&
      `${names.format(left)} ${left.length === 1 ? "stays" : "stay"} open. What comes back from ${left.length === 1 ? "it" : "them"} later goes to ${to}.`,
    waiting > 0 &&
      `${several(waiting, "message")} still ${waiting === 1 ? "waits for its" : "wait for their"} turn here, and will never be sent. Send ${waiting === 1 ? "it" : "them"} first, or take ${waiting === 1 ? "it" : "them"} back, if you want to keep ${waiting === 1 ? "it" : "them"}.`,
    tasks,
    busy !== null &&
      (busy === "merge_target_busy"
        ? `An agent is writing in ${nameOfLine(session, threads, known(threads, preview.into))}. This can go on once that is done.`
        : "An agent is writing in this thread. This can go on once that is done, or once you stop it."),
  ].filter((line) => typeof line === "string");
  if (lines.length === 0) return null;
  return (
    <ul className="facts-before">
      {lines.map((line) => (
        <li key={line}>{line}</li>
      ))}
    </ul>
  );
}

/** What is different from the last time that the user looked. */
function News({
  session,
  threads,
  state: { isOutdated, isTouched, look, last },
}: Where & { state: State }) {
  if (isOutdated)
    return (
      <p className="notice" role="status">
        {isTouched
          ? "Something was said or deleted in this thread since you looked."
          : "Other threads have changed since you looked, and that can change where this goes."}{" "}
        What you wrote stays.
      </p>
    );
  if (!look || !last) return null;
  const [was, is] = [last.preview, look.preview];
  const more = is.messages - was.messages;
  const news = [
    was.into?.id !== is.into?.id &&
      `This goes to ${nameOfLine(session, threads, known(threads, is.into))} now, and no longer to ${nameOfLine(session, threads, known(threads, was.into))}.`,
    more > 0 &&
      `${several(more, "message")} more ${more === 1 ? "was" : "were"} said in this thread.`,
    isTouched &&
      more <= 0 &&
      "Something in this thread was changed or deleted.",
    is.waiting !== was.waiting &&
      (is.waiting === 0
        ? "No message waits for its turn any more."
        : `${several(is.waiting, "message")} ${is.waiting === 1 ? "waits" : "wait"} for a turn now.`),
    ids(was) !== ids(is) && "Other threads stay behind than before.",
  ].filter((line) => typeof line === "string");
  if (news.length === 0) return null;
  return (
    <p className="notice" role="status">
      This is new since you last looked. {news.join(" ")} What you wrote is
      still there.
    </p>
  );
}

const ids = ({ open_children }: MergePreview) =>
  open_children.map(({ id }) => id).join();
