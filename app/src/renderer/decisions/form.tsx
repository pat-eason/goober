// The fields in which the user writes a question: a new one, or other words for
// one that waits. What is in them is kept in data/drafts.ts with every letter.

import { DECISION_LIMITS, type Decision, type Project } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { Plain } from "../chat/text/text.tsx";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  PlusIcon,
  Problem,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { reword } from "./data/decisions.ts";
import {
  type Draft,
  keepDraft,
  newIn,
  toSend,
  type Words,
  wordsOf,
} from "./data/drafts.ts";
import { FORM } from "./words.ts";

/** A question has no fewer answers. */
const LEAST = 2;

function WordsForm({
  name,
  words,
  write,
  busy,
  problem,
  action,
  save,
  leave,
}: {
  /** For a screen reader: what is written here. */
  name: string;
  words: Words;
  write: (words: Words) => void;
  busy: boolean;
  problem: string | undefined;
  action: string;
  save: () => void;
  leave: () => void;
}) {
  const form = useRef<HTMLFormElement>(null);
  const [missing, setMissing] = useState<string>();
  const { question, answers } = words;
  useEffect(() => {
    // It is there because the user has just asked for it.
    form.current?.scrollIntoView({ block: "nearest" });
    form.current?.querySelector("input")?.focus({ preventScroll: true });
  }, []);
  const submit = () => {
    if (busy) return;
    const { question, answers } = toSend(words);
    const lacks =
      question === ""
        ? FORM.noQuestion
        : answers.length < LEAST
          ? FORM.noAnswers
          : undefined;
    setMissing(lacks);
    if (lacks === undefined) return save();
    const fields = [...(form.current?.querySelectorAll("input") ?? [])];
    fields.find(({ value }) => value.trim() === "")?.focus();
  };
  const set = (at: number, text: string) =>
    write({ question, answers: answers.with(at, text) });
  return (
    <form
      ref={form}
      className="decision-form"
      aria-label={name}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.preventDefault();
        event.stopPropagation();
        leave();
      }}
    >
      <TextField
        label={FORM.question}
        note={FORM.note}
        value={question}
        maxLength={DECISION_LIMITS.question}
        onText={(question) => write({ question, answers })}
      />
      {answers.map((answer, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: a field is its place.
        <div key={at} className="decision-field">
          <TextField
            label={FORM.answer(at + 1)}
            value={answer}
            maxLength={DECISION_LIMITS.answer}
            onText={(text) => set(at, text)}
          />
          {answers.length > LEAST && (
            <Button
              weight="quiet"
              aria-label={FORM.remove(at + 1)}
              onClick={() =>
                write({ question, answers: answers.toSpliced(at, 1) })
              }
            >
              Remove
            </Button>
          )}
        </div>
      ))}
      {answers.length < DECISION_LIMITS.answers && (
        <div className="buttons decision-buttons">
          <Button
            weight="quiet"
            onClick={() => {
              write({ question, answers: [...answers, ""] });
              requestAnimationFrame(() =>
                [...(form.current?.querySelectorAll("input") ?? [])]
                  .at(-1)
                  ?.focus(),
              );
            }}
          >
            <PlusIcon />
            {FORM.more}
          </Button>
        </div>
      )}
      <div className="buttons">
        <Button weight="main" type="submit" busy={busy}>
          {action}
        </Button>
        <Button weight="quiet" onClick={leave}>
          {FORM.cancel}
        </Button>
      </div>
      {(missing ?? problem) !== undefined && (
        <Problem>{missing ?? problem}</Problem>
      )}
    </form>
  );
}

/** A question of the user's own, for the plan of this session. */
export function NewForm({
  project,
  session,
  draft,
  leave,
}: {
  project: Project;
  session: string;
  draft: Draft;
  /** The form is about to go, and the keyboard goes on somewhere else. */
  leave: () => void;
}) {
  const { busy, problem, run } = useAction(FORM.notAdded);
  const id = newIn(session);
  const over = () => {
    keepDraft(id, undefined);
    leave();
  };
  return (
    <WordsForm
      name={FORM.begin}
      words={draft.words}
      write={(words) => keepDraft(id, { ...draft, words })}
      busy={busy}
      problem={problem}
      action={FORM.add}
      save={() =>
        void run(async () => {
          const { value } = await call("decisions.add", {
            project_id: project.id,
            session_id: session,
            ...toSend(draft.words),
          });
          announce(FORM.isAdded(value.number));
          over();
        })
      }
      leave={over}
    />
  );
}

/** Other words for one that waits. */
export function EditForm({
  decision,
  draft,
  leave,
}: {
  decision: Decision;
  draft: Draft;
  leave: () => void;
}) {
  const { id, number, revision } = decision;
  const { busy, problem, run } = useAction(FORM.notSaved);
  const [isLate, setLate] = useState(false);
  // Somebody else was faster. The user gets to see that before it is gone.
  const isOther = revision !== draft.from?.revision;
  const over = () => {
    keepDraft(id, undefined);
    leave();
  };
  return (
    <>
      {isLate && <p className="waiting-notice">{FORM.tried}</p>}
      {isOther && (
        <>
          <p>{FORM.changed}</p>
          <AsWritten words={wordsOf(decision)} />
        </>
      )}
      <WordsForm
        name={FORM.name(number)}
        words={draft.words}
        write={(words) => keepDraft(id, { ...draft, words })}
        busy={busy}
        problem={problem}
        action={isOther ? FORM.saveOver : FORM.save}
        save={() =>
          void run(async () => {
            const isDone = await reword(decision, toSend(draft.words));
            setLate(!isDone);
            if (!isDone) return;
            announce(FORM.isSaved(number));
            over();
          })
        }
        leave={over}
      />
    </>
  );
}

/** What the user was changing in one that isn't open any more. */
export function Stray({ id, draft }: { id: string; draft: Draft }) {
  if (draft.from === undefined) return null;
  return (
    <div className="decision" data-stray={id}>
      <p>{FORM.isGone(draft.from.number)}</p>
      <AsWritten words={draft.words} />
      <div className="buttons decision-buttons">
        <Button weight="quiet" onClick={() => keepDraft(id, undefined)}>
          {FORM.forget}
        </Button>
      </div>
    </div>
  );
}

const AsWritten = ({ words: { question, answers } }: { words: Words }) => (
  <div>
    <p>
      <Plain>{question}</Plain>
    </p>
    <ol>
      {answers.map((answer, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: they never change.
        <li key={at}>
          <Plain>{answer}</Plain>
        </li>
      ))}
    </ol>
  </div>
);
