// Writing in a document. It is the text as it was typed, as wide and as large as it
// is read. There is no button to save: see data/papers.ts for when that is done.
// What somebody else writes meanwhile never takes the place of what the user has.

import type { DecisionWriter } from "@goober/protocol";
import {
  type KeyboardEvent,
  type Ref,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Writer } from "../../../decisions/answers.tsx";
import { plainName } from "../../../identifiers/names.tsx";
import { explainCode } from "../../../nav/data/problems.ts";
import { useAll } from "../../../nav/data/workspace.ts";
import { announce, toast } from "../../../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../../../settings/parts/parts.tsx";
import { Comparison } from "./comparison.tsx";
import { movedWith } from "./data/caret.ts";
import { papers, readAnew } from "./data/documents.ts";
import { FIRST_TITLE, isUnsaved, type Paper } from "./data/papers.ts";
import { goOnAt, spotWritten, takeSpot, writeAt } from "./place.ts";
import { CONFLICT, EDITOR } from "./words.ts";

const LOST: ReadonlySet<string> = new Set(["not_connected", "connection_lost"]);

export function Editor({
  paper,
  heading: Heading,
}: {
  paper: Paper;
  /** Said by a screen reader, where the title stands to be read otherwise. */
  heading: "h2" | "h3";
}) {
  const { key, id, title, text, theirs, renewed, problem } = paper;
  const field = useRef<HTMLTextAreaElement>(null);
  const name = useRef<HTMLInputElement>(null);
  const question = useRef<HTMLElement>(null);
  const named = useId();
  const hint = useId();
  const [isCompared, setIsCompared] = useState(false);
  const them = useAll("agents").get(theirs?.by.agent_id ?? "");
  const theirName = them && plainName(them.name);
  const { busy, run } = useAction();

  // Whoever clicked goes on right there. Whoever only comes back to this tab does
  // not lose the keyboard to it.
  useLayoutEffect(() => {
    const spot = takeSpot(id ?? key);
    if (spot === undefined || field.current === null) return;
    if (spot.begins === undefined) writeAt(field.current, spot);
    else (spot.begins === "title" ? name : field).current?.focus();
  }, [id, key]);

  // Another tab takes this one's place, or the user goes to another page.
  useEffect(() => () => void papers.save(key), [key]);

  // The field puts the caret at the end when it gets another text.
  const last = useRef({ text, at: 0 });
  useLayoutEffect(() => {
    const it = field.current;
    const { text: before, at } = last.current;
    if (it === null || before === text) return;
    last.current = { text, at };
    if (renewed === undefined || document.activeElement !== it) return;
    const caret = movedWith(before, text, at);
    it.setSelectionRange(caret, caret);
  }, [text, renewed]);
  const noteCaret = (it: HTMLTextAreaElement) => {
    last.current = { text: it.value, at: it.selectionStart };
  };

  const leave = () =>
    run(async () => {
      const spot = field.current ? spotWritten(field.current) : undefined;
      if (!(await papers.save(key))) {
        if (papers.get(key)?.theirs === undefined) announce(EDITOR.notSaved);
        // It stays open until the user has said which text counts.
        else requestAnimationFrame(() => question.current?.focus());
        return;
      }
      const now = papers.get(key)?.id;
      if (now !== undefined) {
        // So that the old text isn't there for a moment.
        await readAnew(now).catch(() => {});
        if (spot) goOnAt({ id: now, ...spot });
      }
      await papers.leave(key);
    });
  const keyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const isDone = event.key === "Enter" && event.metaKey;
    if (event.key !== "Escape" && !isDone) return;
    event.preventDefault();
    void leave();
  };

  return (
    <section
      className="plan-part doc doc-editor"
      aria-labelledby={named}
      onKeyDown={keyDown}
      onBlur={({ currentTarget, relatedTarget }) => {
        if (!currentTarget.contains(relatedTarget)) void papers.save(key);
      }}
    >
      <header className="doc-head">
        <Heading id={named} tabIndex={-1} className="unseen">
          {EDITOR.heading}
        </Heading>
        <div>
          <input
            ref={name}
            type="text"
            className="doc-title"
            data-level={Heading}
            aria-label={EDITOR.title}
            placeholder={paper.base?.title ?? FIRST_TITLE}
            maxLength={120}
            dir="auto"
            autoComplete="off"
            value={title}
            onChange={({ target }) => papers.type(key, { title: target.value })}
          />
          <p className="doc-facts" id={hint}>
            {EDITOR.hint}
          </p>
        </div>
        <div className="buttons">
          <Button busy={busy} onClick={() => void leave()}>
            {EDITOR.done}
          </Button>
        </div>
        {/* What the user has to know stays there, also far down in the text. */}
        {theirs !== undefined && (
          <Conflict
            ref={question}
            of={paper}
            by={theirs.by}
            name={theirName}
            toText={() => field.current?.focus({ preventScroll: true })}
            isCompared={isCompared}
            compare={setIsCompared}
          />
        )}
        {renewed !== undefined && (
          <p className="doc-note" role="status">
            {renewed.kind === "user" ? (
              EDITOR.renewedElsewhere
            ) : (
              <>
                <Writer of={renewed} /> {EDITOR.renewed}
              </>
            )}
          </p>
        )}
        {problem !== undefined &&
          (LOST.has(problem) ? (
            <p className="doc-note" role="status">
              {EDITOR.lost}
            </p>
          ) : (
            <div className="doc-problem">
              <Problem>
                {EDITOR.notSaved} {explainCode(problem)}
              </Problem>
              {isUnsaved(paper) && (
                <Button weight="quiet" onClick={() => papers.discard(key)}>
                  {EDITOR.discard}
                </Button>
              )}
            </div>
          ))}
      </header>
      {theirs !== undefined && isCompared && (
        <Comparison before={theirs.text} now={text} name={theirName} />
      )}
      <div className="doc-field">
        <textarea
          ref={field}
          aria-label={EDITOR.text}
          aria-describedby={hint}
          placeholder={EDITOR.placeholder}
          dir="auto"
          spellCheck
          value={text}
          onChange={({ target }) => {
            noteCaret(target);
            papers.type(key, { text: target.value });
          }}
          onSelect={({ currentTarget }) => noteCaret(currentTarget)}
        />
      </div>
    </section>
  );
}

/** Both have written something, and only the user knows which of it counts. */
function Conflict({
  ref,
  of: { key },
  by,
  name,
  toText,
  isCompared,
  compare,
}: {
  ref: Ref<HTMLElement>;
  of: Paper;
  /** Who wrote the other one. */
  by: DecisionWriter;
  /** What they are called, if it is an agent. */
  name: string | undefined;
  /** The buttons go away with this, and the keyboard goes on in the text. */
  toText: () => void;
  isCompared: boolean;
  compare: (isCompared: boolean) => void;
}) {
  const { busy, run } = useAction(EDITOR.notSaved);
  const title = useId();
  return (
    <section
      ref={ref}
      tabIndex={-1}
      className="doc-conflict"
      aria-labelledby={title}
      data-conflict=""
    >
      <p id={title} role="alert">
        <strong>
          {by.kind === "user" ? (
            CONFLICT.elsewhere
          ) : (
            <>
              <Writer of={by} /> {CONFLICT.title}
            </>
          )}
        </strong>{" "}
        {CONFLICT.what}
      </p>
      <div className="buttons">
        <Button
          busy={busy}
          onClick={() =>
            void run(() => {
              const saved = papers.keepMine(key);
              // Whoever goes on typing doesn't wait for the engine.
              toText();
              compare(false);
              return saved;
            })
          }
        >
          {CONFLICT.mine}
        </Button>
        <Button
          busy={busy}
          onClick={() =>
            void run(async () => {
              const undo = await papers.takeTheirs(key);
              if (undo === undefined) return;
              toText();
              compare(false);
              toast({ text: CONFLICT.took(name), undo });
            })
          }
        >
          {CONFLICT.theirs(name)}
        </Button>
        <Button
          weight="quiet"
          aria-expanded={isCompared}
          onClick={() => compare(!isCompared)}
        >
          {isCompared ? CONFLICT.hide : CONFLICT.both}
        </Button>
      </div>
    </section>
  );
}
