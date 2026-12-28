// The field in which the user writes. What is in it is a draft that outlives the
// field: see data/outbox.ts.

import { CHAT_LIMITS } from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Avatar } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import type { AgentEntry } from "../nav/data/workspace.ts";
import { Button, Problem } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Line } from "./data/conversation.ts";
import { type Member, mentions, stillToAnswer } from "./data/mentions.ts";
import { outbox, useDraft, useHasWritten } from "./data/talk.ts";

/** Somebody who can be asked here. */
export interface Participant extends Member {
  agent: AgentEntry;
  /** In the list of all agents, for the colour. */
  place: number;
}

export interface ComposerHandle {
  focus(): void;
}

const names = new Intl.ListFormat("en");

/** What a mention does, where more than one takes part. */
export const whoIsAsked = (lead: string): string =>
  `Mention somebody with @, and only they are asked. Without a mention, ${lead} answers.`;

export function Composer({
  line,
  label,
  hint,
  participants,
  lead,
  send,
  busy,
  before,
  choices,
  buttons,
  action,
  nobody = "Nobody here can answer.",
  after,
  isHeld = false,
  ref,
}: {
  line: Line;
  /** "Message Payment step", or the id of what says it on the screen. */
  label: string | { id: string };
  /** In the empty field, instead of the label. */
  hint?: string | undefined;
  participants: readonly Participant[];
  lead: Participant | undefined;
  /** False when nothing was taken, and the text stays. */
  send: (text: string) => boolean;
  /** Somebody is answering, so a message waits. */
  busy: boolean;
  /** Lines above the field, in the same frame. */
  before?: ReactNode;
  /** What else there is to choose for the message, below the field. */
  choices?: ReactNode;
  /** More buttons, after the one that mentions somebody. */
  buttons?: ReactNode;
  /** What sending does here, in a word, where it is more than that. */
  action?: { name: string; busy: boolean; ready: boolean };
  /** Said when there is nobody to answer. */
  nobody?: string;
  /** More about the answers, after who gives them. */
  after?: ReactNode;
  /** Above the field it says why no answer can come, so nobody is promised here. */
  isHeld?: boolean;
  ref?: Ref<ComposerHandle>;
}) {
  const text = useDraft(line);
  const isEmpty = !useHasWritten(line);
  const named = typeof label === "string";
  const field = useRef<HTMLTextAreaElement>(null);
  const [problem, setProblem] = useState<string>();
  const menu = useMentions(field, text, participants, lead, (text) =>
    write(text),
  );
  const note = useId();
  const length = [...text].length;
  const tooLong = length > CHAT_LIMITS.message;
  const isLeadAlone =
    participants.length > 1 && mentions(text, participants).length === 0;
  useImperativeHandle(ref, () => ({ focus: () => field.current?.focus() }), []);
  // Writing goes on after what is there. A new field begins before it.
  useLayoutEffect(() => {
    const end = field.current?.value.length ?? 0;
    field.current?.setSelectionRange(end, end);
  }, []);

  const write = (text: string) => {
    setProblem(undefined);
    outbox.setDraft(line, text);
  };
  const submit = () => {
    if (isEmpty) {
      // Whoever has pressed the button still has to write something.
      field.current?.focus();
      return;
    }
    if (tooLong) {
      const more = (length - CHAT_LIMITS.message).toLocaleString("en");
      setProblem(
        `That's ${more} characters more than fit into one message. Send it in parts.`,
      );
      return;
    }
    if (!send(text)) return;
    setProblem(undefined);
    outbox.beginAgain(line);
  };
  const keyDown = (event: KeyboardEvent) => {
    // Enter also ends the choice of a character in some input methods.
    if (event.nativeEvent.isComposing || menu.keyDown(event)) return;
    if (event.key !== "Enter" || event.shiftKey) return;
    event.preventDefault();
    if (!event.repeat) submit();
  };

  return (
    <div className="composer">
      {before}
      <form
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        {menu.list}
        <textarea
          ref={field}
          dir="auto"
          aria-label={named ? label : undefined}
          aria-labelledby={named ? undefined : label.id}
          aria-describedby={note}
          aria-invalid={tooLong || undefined}
          placeholder={
            named ? `${hint ?? label}. Use @ to ask somebody.` : hint
          }
          value={text}
          onChange={({ target }) => write(target.value)}
          onKeyDown={keyDown}
          {...menu.field}
        />
        {problem !== undefined && <Problem>{problem}</Problem>}
        <div className="composer-row">
          {choices}
          {named && (
            <Button
              weight="quiet"
              aria-label="Mention an agent"
              title="Mention an agent"
              onClick={menu.open}
            >
              <AtIcon />
            </Button>
          )}
          {buttons}
          <div className="composer-end">
            <p className="note composer-note" id={note}>
              {(!isHeld || participants.length === 0) && (
                <WhoAnswers
                  text={text}
                  participants={participants}
                  lead={lead}
                  busy={busy}
                  nobody={nobody}
                />
              )}
              {/* Elsewhere the empty field says it. */}
              {!named && isLeadAlone && " Type @ to ask others."}
              {!isHeld && after}
            </p>
            <Button
              type="submit"
              weight="main"
              busy={action?.busy ?? false}
              aria-label={action ? undefined : "Send"}
              title={`${action?.name ?? "Send"}. Shift and Enter begin a new line.`}
              data-empty={isEmpty || action?.ready === false || undefined}
            >
              {action?.name}
              <SendIcon />
            </Button>
          </div>
        </div>
      </form>
    </div>
  );
}

/** Whom the engine will ask, and in which order. */
function WhoAnswers({
  text,
  participants,
  lead,
  busy,
  nobody,
}: {
  text: string;
  participants: readonly Participant[];
  lead: Participant | undefined;
  busy: boolean;
  nobody: string;
}) {
  const due = stillToAnswer(text, participants, lead);
  if (due.length === 0) return nobody;
  const all = names.format(due.map(({ agent }) => plainName(agent.name)));
  const order = due.length > 1 ? ", in this order" : "";
  return `${all} ${due.length === 1 ? "answers" : "answer"}${order}${busy ? ", once this is over" : ""}.`;
}

// Mentioning ----------------------------------------------------------------------

/** What is being written right before the caret, if it can be a mention. */
function partAt(
  text: string,
  caret: number,
): { from: number; part: string } | undefined {
  const found = /(?:^|[^\p{L}\p{N}_\-.+/\\@])@([A-Za-z0-9_-]*)$/u.exec(
    text.slice(Math.max(0, caret - 40), caret),
  );
  const part = found?.[1];
  return part === undefined
    ? undefined
    : { from: caret - part.length - 1, part };
}

/**
 * A list of who can be mentioned, for as long as an `@` is being written. The
 * keyboard stays in the field.
 */
function useMentions(
  field: React.RefObject<HTMLTextAreaElement | null>,
  text: string,
  participants: readonly Participant[],
  lead: Participant | undefined,
  write: (text: string) => void,
) {
  const [caret, setCaret] = useState<number>();
  const [at, setAt] = useState(0);
  const id = useId();
  /** Where the caret goes once the text is there. */
  const wanted = useRef<number>(undefined);
  useLayoutEffect(() => {
    if (wanted.current === undefined) return;
    field.current?.setSelectionRange(wanted.current, wanted.current);
    setCaret(wanted.current);
    wanted.current = undefined;
  });

  const found = caret === undefined ? undefined : partAt(text, caret);
  const part = found?.part.toLowerCase() ?? "";
  const fits = ({ handle, agent }: Participant) =>
    handle !== "" &&
    (handle.toLowerCase().startsWith(part) ||
      written(agent.name).toLowerCase().startsWith(part));
  const options = found ? participants.filter(fits) : [];
  // Once it is written out there is nothing to choose, and Enter sends.
  const isDone =
    options.length === 1 && options[0]?.handle.toLowerCase() === part;
  const isOpen = options.length > 0 && !isDone;
  // With one agent it is all the same.
  const hasHelp = lead !== undefined && participants.length > 1;
  const chosen = Math.min(at, options.length - 1);
  const close = () => setCaret(undefined);

  const choose = (participant: Participant | undefined) => {
    if (!found || !participant || caret === undefined) return;
    const rest = text.slice(caret);
    const mention = `@${participant.handle}${/^\s/.test(rest) ? "" : " "}`;
    wanted.current = found.from + mention.length;
    write(text.slice(0, found.from) + mention + rest);
    // It is written out now, and nothing of it is left to choose.
    setAt(0);
    field.current?.focus();
  };
  const follow = () => {
    const { current } = field;
    const isAt = current?.selectionStart === current?.selectionEnd;
    setCaret(isAt ? current?.selectionStart : undefined);
  };

  return {
    open: () => {
      const { current } = field;
      if (!current) return;
      const { selectionStart: start, selectionEnd: end } = current;
      const before = text.slice(0, start);
      const mark = /(^|\s)$/.test(before) ? "@" : " @";
      wanted.current = start + mark.length;
      write(before + mark + text.slice(end));
      setAt(0);
      current.focus();
    },
    /** True when the key was for the list. */
    keyDown: (event: KeyboardEvent): boolean => {
      if (!isOpen) return false;
      const { key, shiftKey, ctrlKey } = event;
      // With Control it leads to the next session.
      const takes = key === "Enter" || (key === "Tab" && !ctrlKey);
      if (key === "ArrowDown") setAt((chosen + 1) % options.length);
      else if (key === "ArrowUp")
        setAt((chosen + options.length - 1) % options.length);
      else if (takes && !shiftKey) choose(options[chosen]);
      else if (key === "Escape") close();
      else return false;
      event.preventDefault();
      event.stopPropagation();
      return true;
    },
    field: {
      onSelect: follow,
      onBlur: close,
      "aria-autocomplete": "list",
      "aria-controls": isOpen ? id : undefined,
      "aria-activedescendant": isOpen ? `${id}-${chosen}` : undefined,
    } as const,
    list: isOpen && (
      <div className="mentions">
        <div
          role="listbox"
          id={id}
          aria-label="Agents"
          aria-describedby={hasHelp ? `${id}-help` : undefined}
        >
          {options.map((each, index) => (
            // The keyboard is in the field, which names the one that is chosen.
            // biome-ignore lint/a11y/useKeyWithClickEvents: the field has the keys.
            // biome-ignore lint/a11y/useFocusableInteractive: the same.
            <div
              key={each.id}
              id={`${id}-${index}`}
              className="mention-option"
              role="option"
              aria-selected={index === chosen}
              // Or the field would lose the keyboard, and the list would close.
              onPointerDown={(event) => event.preventDefault()}
              onClick={() => choose(each)}
            >
              <Avatar name={written(each.agent.name)} place={each.place} />
              <Name of={each.agent.name} />
              <span className="note">@{each.handle}</span>
            </div>
          ))}
        </div>
        {hasHelp && (
          <p className="note mentions-help" id={`${id}-help`}>
            Only whoever you mention is asked. Without a mention,{" "}
            {plainName(lead.agent.name)} answers.
          </p>
        )}
      </div>
    ),
  };
}

const AtIcon = () => (
  <Icon>
    <circle cx="8" cy="8" r="2.4" />
    <path d="M10.400 5.600v3.200c0 2 2.800 1.800 2.800-.8A5.200 5.200 0 1 0 11 12.300" />
  </Icon>
);

const SendIcon = () => (
  <Icon>
    <path d="M8 13V3M4 7l4-4 4 4" />
  </Icon>
);
