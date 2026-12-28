// The user's part of what a coding tool gets: to read, with where it is from, and
// to write. It is read first. Only a click on Edit makes a field of it, so nobody
// changes it by accident.

import { type ReactNode, useId, useLayoutEffect, useRef } from "react";
import { plainName } from "../identifiers/names.tsx";
import { useOne } from "../nav/data/workspace.ts";
import { openMessage } from "../search/go.ts";
import { Button, useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { usePlace } from "../tasks/text.tsx";
import { TASK } from "../tasks/words.ts";
import type { Brief, From } from "./data/briefs.ts";
import { CameFromDraft, Mark, useOfferedWords } from "./draft.tsx";
import { FROM, PAGE } from "./words.ts";

export function Reading({
  title,
  isNamed,
  from,
  action,
  children,
}: {
  title: string;
  /** The title is there to be seen. Without that it is only read out. */
  isNamed: boolean;
  from: ReactNode;
  /** What can be done with the text. Undefined when it is only to read. */
  action: { label: string; go: () => void } | undefined;
  children: ReactNode;
}) {
  const heading = useId();
  const isEmpty = !isNamed && !from && action === undefined;
  return (
    <section className="handoff-what" aria-labelledby={heading}>
      <header className={isEmpty ? undefined : "plan-part-head"}>
        <h3
          id={heading}
          className={isNamed ? undefined : "unseen"}
          tabIndex={-1}
        >
          {title}
        </h3>
        {!isNamed && from}
        {action && (
          <Button weight="quiet" onClick={action.go}>
            {action.label}
          </Button>
        )}
      </header>
      {isNamed && from}
      {children}
    </section>
  );
}

export function Writing({
  title,
  text,
  before,
  write,
  done,
  brief,
  draft,
}: {
  title: string;
  text: string;
  /** What it was when the user began. Undefined when they began with nothing. */
  before: string | undefined;
  write: (text: string) => void;
  done: () => void;
  brief: Brief | undefined;
  /** What an agent writes, or could write. See draft.tsx. */
  draft: ReactNode;
}) {
  const id = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  // It is the one thing to do here, and the user has asked for it.
  useLayoutEffect(() => {
    const it = field.current;
    it?.focus({ preventScroll: true });
    it?.setSelectionRange(it.value.length, it.value.length);
  }, []);
  return (
    <section className="handoff-what" aria-labelledby={id}>
      <header className="plan-part-head">
        <h3>
          <label id={id} htmlFor={`${id}-field`}>
            {title}
          </label>
        </h3>
        {before !== undefined && text !== before && (
          <Button
            weight="quiet"
            onClick={() => {
              write(before);
              field.current?.focus();
            }}
          >
            {PAGE.undo}
          </Button>
        )}
      </header>
      {brief?.from?.draft && (
        <div className="handoff-from">
          <Mark of={brief.from.draft} />
        </div>
      )}
      {draft}
      <textarea
        ref={field}
        id={`${id}-field`}
        className="input area handoff-field"
        dir="auto"
        placeholder={PAGE.empty}
        value={text}
        onChange={({ target }) => write(target.value)}
        onKeyDown={(event) => {
          // For whoever has their hands on the keys. It starts nothing.
          const isDone =
            event.key === "Enter" && (event.metaKey || event.ctrlKey);
          if (!isDone) return;
          event.preventDefault();
          if (!event.repeat && text.trim() !== "") done();
        }}
      />
    </section>
  );
}

/** The user came from a message and has a text of their own here. */
export const Offered = ({
  brief,
  choose,
}: {
  /** What is there. */
  brief: Brief | undefined;
  /** Whether they want the message. */
  choose: (isTaken: boolean) => void;
}) => (
  <div className="handoff-offered" role="status">
    <p>{useOfferedWords(brief)}</p>
    <Button onClick={() => choose(true)}>{FROM.take}</Button>
    <Button weight="quiet" onClick={() => choose(false)}>
      {FROM.keep}
    </Button>
  </div>
);

/**
 * Where the text is from, with the way to there. A word about what the agent had
 * read before it said this belongs here, once messages say so.
 */
export function CameFrom({
  session,
  brief: { from, isChanged },
  hasTasks,
}: {
  session: string;
  brief: Brief;
  /** Some go along with the text. */
  hasTasks: boolean;
}) {
  if (from === undefined) return <p className="handoff-from">{FROM.own}</p>;
  if (from.draft)
    return (
      <CameFromDraft
        {...{ session, from, isChanged, hasTasks }}
        draft={from.draft}
      />
    );
  return (
    <p className="handoff-from">
      <Said session={session} from={from} />
      {isChanged && ` ${FROM.isChanged}`}{" "}
      {from.message !== undefined && <ToMessage id={from.message} />}
    </p>
  );
}

/** Of the main line it goes without saying. A thread is named. */
function Said({
  session,
  from: { agent: id, thread },
}: {
  session: string;
  from: From;
}): string {
  const agent = useOne("agents", id ?? "");
  const name = usePlace(session, thread ?? null);
  const place = thread === undefined ? undefined : name;
  return FROM.said(
    id === undefined ? "you" : plainName(agent?.name, "an agent"),
    place,
  );
}

function ToMessage({ id }: { id: string }) {
  const { busy, problem, run } = useAction();
  if (problem !== undefined) return problem;
  return (
    <button
      type="button"
      className="plan-link"
      aria-disabled={busy || undefined}
      onClick={() =>
        void run(async () =>
          openMessage((await call("message.get", { id })).value),
        )
      }
    >
      {TASK.seeMessage}
    </button>
  );
}
