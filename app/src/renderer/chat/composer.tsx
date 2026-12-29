// The field in which the user writes. What is in it is a draft that outlives the
// field: see data/outbox.ts.

import {
  CHAT_LIMITS,
  type Place,
  type Project,
  type SkillRef,
} from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useEffect,
  useEffectEvent,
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
import { outbox, useBegun, useDraft, useHasWritten } from "./data/talk.ts";
import { useMentions } from "./mention-list.tsx";
import { useCaret, useOptions } from "./options.tsx";
import { useCommands } from "./skills/commands.tsx";
import {
  choose,
  nameFirst,
  nameIn,
  nameIs,
  ownPart,
  slashAt,
} from "./skills/data.ts";
import {
  GoingLine,
  HintBehind,
  useGoing,
  whatStopsIt,
} from "./skills/going.tsx";
import { SlashIcon, useSlash } from "./skills/list.tsx";
import { SKILLS } from "./skills/words.ts";
import "./skills/skills.css";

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
  place,
  lead,
  send,
  busy,
  before,
  choices,
  buttons,
  stop,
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
  /** Whose files can be named and whose skills can be used, if any can. */
  project?: Project | undefined;
  /** The tabs that this is one of. On the home screen there are none. */
  place?: Place | undefined;
  lead: Participant | undefined;
  /** False when nothing was taken, and the text stays. */
  send: (text: string, skill?: SkillRef) => boolean;
  /** Somebody is answering, so a message waits. */
  busy: boolean;
  /** Lines above the field, in the same frame. */
  before?: ReactNode;
  /** What else there is to choose for the message, below the field. */
  choices?: ReactNode;
  /** More buttons, after the one that mentions somebody. */
  buttons?: ReactNode;
  /** While somebody is writing, beside the button that sends. */
  stop?: ReactNode;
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
  const begun = useBegun(line);
  const own = ownPart(text, begun);
  const isEmpty = !useHasWritten(line);
  const named = typeof label === "string";
  const field = useRef<HTMLTextAreaElement>(null);
  const [problem, setProblem] = useState<string>();
  const [isHere, setHere] = useState(false);
  /**
   * What the line below the field named as the user sent this text, while nobody knows
   * yet whether that is what goes along.
   */
  const [asked, setAsked] = useState<{ text: string; named: string }>();
  const isWaiting = asked !== undefined;
  /** The line has named something else since, and the user hasn't answered that. */
  const [isNew, setNew] = useState(false);
  const note = useId();
  const length = [...text].length;
  const tooLong = length > CHAT_LIMITS.message;
  useImperativeHandle(ref, () => ({ focus: () => field.current?.focus() }), []);
  // Writing goes on after what is there. A new field begins before it.
  useLayoutEffect(() => {
    const end = field.current?.value.length ?? 0;
    field.current?.setSelectionRange(end, end);
  }, []);

  const write = (text: string) => {
    setProblem(undefined);
    setAsked(undefined);
    setNew(false);
    nameIs(line, nameIn(ownPart(text, begun)));
    outbox.setDraft(line, text);
  };
  const caret = useCaret(field);
  /** Writes a word in place of what is there, and goes on after it. */
  const put = (from: number, to: number, word: string) => {
    const rest = text.slice(to);
    const gap = /^[ \t]/.test(rest) ? "" : " ";
    write(text.slice(0, from) + word + gap + rest);
    caret.goTo(from + word.length + 1);
  };
  const who = { participants, others, lead, project, place };
  const people = useMentions(text, caret.at, who, put);
  const going = useGoing(line, { text, begun }, project?.id, isHere, isWaiting);
  const { entry, fate } = going;
  const commands = useCommands(
    project?.id,
    typeof place === "object" && "session" in place ? place.session : undefined,
  );
  const slash =
    caret.at === undefined ? undefined : slashAt(text, caret.at, begun);
  const skills = useSlash(
    slash,
    going.known,
    fate.is === "gone",
    () => commands(field.current),
    project,
    {
      skill(skill) {
        choose(line, skill);
        if (slash) put(slash.from, slash.to, `/${skill.name}`);
      },
      command(it) {
        if (slash)
          write(
            text.slice(0, slash.from) + text.slice(slash.to).replace(/^ /, ""),
          );
        caret.leave();
        it.run();
      },
    },
  );
  const menu = useOptions(skills ?? people, caret);

  /** What goes out, and to whom. */
  const said = entry ? nameFirst(text, begun) : text;
  const due = stillToAnswer(said, participants, lead);
  const isLeadAlone =
    participants.length > 1 && mentions(text, participants).length === 0;

  /** `named` is what the user saw below the field before they sent it. */
  const go = (named: string) => {
    const reason = whatStopsIt(nameIn(own) ?? "", fate);
    if (reason !== undefined) {
      setProblem(reason);
      return;
    }
    if (fate.is !== "text" && named !== going.named) {
      setNew(true);
      return;
    }
    if (!send(said, entry?.skill)) return;
    setProblem(undefined);
    setNew(false);
    nameIs(line, undefined);
    outbox.beginAgain(line);
  };
  const { isSettled } = going;
  const goOn = useEffectEvent((then: { text: string; named: string }) => {
    setAsked(undefined);
    if (then.text === text) go(then.named);
  });
  useEffect(() => {
    if (asked && isSettled) goOn(asked);
  }, [asked, isSettled]);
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
    if (isWaiting) return;
    if (going.isSure) {
      go(going.named);
      return;
    }
    setHere(true);
    going.retry();
    setAsked({ text, named: going.named });
  };
  const keyDown = (event: KeyboardEvent) => {
    // Enter also ends the choice of a character in some input methods.
    if (event.nativeEvent.isComposing || menu.keyDown(event)) return;
    if (event.key !== "Enter" || event.shiftKey) return;
    event.preventDefault();
    if (!event.repeat) submit();
  };

  /** Begins a mention where the user is. */
  const openPeople = () => {
    const { selectionStart: start, selectionEnd: end } = field.current ?? {
      selectionStart: text.length,
      selectionEnd: text.length,
    };
    const mark = /(^|\s)$/.test(text.slice(0, start)) ? "@" : " @";
    write(text.slice(0, start) + mark + text.slice(end));
    caret.goTo(start + mark.length);
  };
  /** A skill comes first, before what is written already. */
  const openSkills = () => {
    const from = text.length - own.trimStart().length;
    const word = slashAt(text, from + 1, begun);
    if (word) {
      caret.goTo(word.to);
      return;
    }
    const rest = text.slice(from);
    write(`${text.slice(0, from)}/${rest === "" ? "" : ` ${rest}`}`);
    caret.goTo(from + 1);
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
        <div className="composer-field">
          <textarea
            ref={field}
            dir="auto"
            aria-label={named ? label : undefined}
            aria-labelledby={named ? undefined : label.id}
            aria-describedby={note}
            aria-invalid={tooLong || undefined}
            placeholder={
              named
                ? `${hint ?? label}. Use @ to ask somebody${project ? " or name a file" : ""}, and / for skills.`
                : hint
            }
            value={text}
            onChange={({ target }) => write(target.value)}
            onKeyDown={keyDown}
            onFocus={() => setHere(true)}
            {...menu.field}
          />
          <HintBehind text={text} own={own} entry={entry} />
        </div>
        <GoingLine
          own={problem === undefined ? own : ""}
          going={going}
          due={due}
          isWaiting={isWaiting}
          isNew={isNew}
        />
        {problem !== undefined && <Problem>{problem}</Problem>}
        <div className="composer-row">
          {choices}
          {named && (
            <>
              <Button
                weight="quiet"
                aria-label={project ? AGENT_OR_FILE : AGENT}
                title={project ? AGENT_OR_FILE : AGENT}
                onClick={openPeople}
              >
                <AtIcon />
              </Button>
              <Button
                weight="quiet"
                aria-label={SKILLS.open}
                title={SKILLS.open}
                onClick={openSkills}
              >
                <SlashIcon />
              </Button>
            </>
          )}
          {buttons}
          <div className="composer-end">
            <p className="note composer-note" id={note}>
              {(!isHeld || participants.length === 0) &&
                whoAnswers(due, busy, nobody)}
              {/* Elsewhere the empty field says it. */}
              {!named && isLeadAlone && " Type @ to ask others."}
              {!named && isEmpty && !isHeld && " Type / to use a skill."}
              {!isHeld && after}
            </p>
            {stop}
            <Button
              type="submit"
              weight="main"
              busy={(action?.busy ?? false) || isWaiting}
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
function whoAnswers(
  due: readonly Participant[],
  busy: boolean,
  nobody: string,
): string {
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
