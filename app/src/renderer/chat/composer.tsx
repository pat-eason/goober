// The field in which the user writes. What is in it is a draft that outlives the
// field: see data/outbox.ts.

import { CHAT_LIMITS, type Project } from "@goober/protocol";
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
import { plainName } from "../identifiers/names.tsx";
import type { AgentEntry } from "../nav/data/workspace.ts";
import { Button, Problem } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Line } from "./data/conversation.ts";
import { type Member, mentions, stillToAnswer } from "./data/mentions.ts";
import { outbox, useDraft, useHasWritten } from "./data/talk.ts";
import { useMentionList } from "./mention-list.tsx";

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

const AGENT = "Mention an agent";
const AGENT_OR_FILE = "Mention an agent or a file";
const NOBODY: readonly Participant[] = [];

export function Composer({
  line,
  label,
  hint,
  participants,
  others = NOBODY,
  project,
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
  /** Who can be mentioned too, and is offered a place here then. */
  others?: readonly Participant[];
  /** Whose files can be named, if any can. */
  project?: Project | undefined;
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
  const who = { participants, others, lead, project };
  const menu = useMentionList(field, text, who, (text) => write(text));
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
            named
              ? `${hint ?? label}. Use @ to ask somebody${project ? " or name a file" : ""}.`
              : hint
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
              aria-label={project ? AGENT_OR_FILE : AGENT}
              title={project ? AGENT_OR_FILE : AGENT}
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
