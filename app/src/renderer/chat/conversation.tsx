// A line of talk on the screen: what was said, what is going on, and the field to
// say something. The main line of a session and a thread in it are the same here.
//
// The places for other parts of the app are the fields of `Extras`, `bar`,
// `buttons` and `begins`. This knows nothing about who uses them.

import {
  type Burst,
  LIMITS,
  type Message,
  type Project,
  type Session,
  type SkillRef,
} from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { readingOf, useReadings } from "../context-meter/data.ts";
import { FindHere } from "../find/here.tsx";
import { isNamesake, plainName, written } from "../identifiers/names.tsx";
import { explainUndone } from "../nav/data/problems.ts";
import { type AgentEntry, useAll, useLimits } from "../nav/data/workspace.ts";
import { ReadingQuestion, useAsksToRead } from "../reading/ask.tsx";
import { useRefusing } from "../reading/data.ts";
import { limitsChosen, useUnits } from "../settings/limits-first.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { Empty } from "../settings/parts/parts.tsx";
import { ToField } from "./bar.tsx";
import {
  Asking,
  LeftWaiting,
  NearlyFull,
  newProviders,
  OutsideNotice,
  ProviderNotice,
  stop,
  Writing,
} from "./bars.tsx";
import "../highlight/highlight.css";
import "./chat.css";
import {
  Composer,
  type ComposerHandle,
  type Participant,
  whoIsAsked,
} from "./composer.tsx";
import { type Conversation, keyOf, type Line } from "./data/conversation.ts";
import { useJoined } from "./data/joined.ts";
import { mentions, outsiders, stillToAnswer } from "./data/mentions.ts";
import {
  outbox,
  useBegun,
  useConversation,
  useDraft,
  useHasWords,
  useShown,
  useUnsent,
  useWanted,
} from "./data/talk.ts";
import { filesIn } from "./files.ts";
import { TalkFinder } from "./finder.ts";
import { JoinedNotice, join } from "./join.tsx";
import { Log, type LogHandle } from "./log.tsx";
import {
  type Extras,
  MessageItem,
  Soon,
  UnsentItem,
  Waiting,
} from "./message.tsx";
import { CantReadNotice, UsingPlans, useCantRead } from "./plans.tsx";
import { LinkQuestion } from "./text/link.tsx";
import { Files, Members } from "./text/text.tsx";

export interface TalkProps extends Extras {
  session: Session;
  project: Project;
  /** A thread of the session. Without one it is the main line. */
  thread?: string | undefined;
  /** What it is called, as part of a sentence. */
  name: string;
  /**
   * Nothing can be said here any more, or not now. Shown in place of the field.
   */
  closed?: ReactNode;
  /** Before the first message, such as where a thread branched off. */
  begins?: ReactNode;
  /**
   * After the last message. What stands here is said by Goober and by nobody who talks,
   * so it is in no message.
   */
  ends?: ReactNode;
  /** The first of the lines above the field. */
  bar?: ReactNode;
  /** Beside the button that mentions somebody. */
  buttons?: ReactNode;
  /** Below the field, or below what is in its place. */
  foot?: ReactNode;
  /**
   * Agents who have answered in what this line begins with. Whoever is asked
   * here for the first time gets that as well.
   */
  answered?: ReadonlySet<string> | undefined;
  /** Each time this grows, the keyboard comes here. */
  turned?: number;
}

/** A session before its first message: who is here, and that nothing began. */
function Untouched({
  session,
  project,
  all,
  lead,
}: {
  session: Session;
  project: Project;
  all: readonly Participant[];
  lead: Participant;
}) {
  const names = all.map(({ agent }) => plainName(agent.name));
  const who = plainName(lead.agent.name);
  const { title } = session;
  // One that somebody has given a name is called by it here too.
  const hasName = written(title) !== "" && !isNamesake(session, project);
  return (
    <div className="log-untouched">
      <h2>
        {hasName
          ? plainName(title)
          : `New session in ${plainName(project.name)}`}
      </h2>
      <p>
        {all.length === 1
          ? `${who} answers.`
          : `${new Intl.ListFormat("en").format(names)} take part. ${whoIsAsked(who)}`}
      </p>
      <p className="soft">
        No agent reads or answers anything until you write.
        {title === null &&
          " Your first words name the session until you give it a name."}
      </p>
    </div>
  );
}

/** In a thread before its first message. Whoever is alone answers anyway. */
function WhoIsAsked({
  line,
  all,
  lead,
}: {
  line: Line;
  all: readonly Participant[];
  lead: Participant;
}) {
  const [author] = mentions(useBegun(line), all);
  const who = plainName(lead.agent.name);
  if (all.length === 1) return null;
  if (!author) return ` ${whoIsAsked(who)}`;
  const name = plainName(author.agent.name);
  return ` ${name} is asked, because this thread began with an answer from ${name}. Take the mention out, and ${who} answers.`;
}

/** Each line has its own, so that nothing of one is left in another. */
export function Talk(props: TalkProps) {
  const line = { session: props.session.id, thread: props.thread };
  return <Open key={keyOf(line)} {...props} />;
}

/** Those who can be asked, in the order of the session, and everybody else. */
export function participantsOf(
  session: Session,
  agents: ReadonlyMap<string, AgentEntry>,
) {
  const places = [...agents.keys()];
  const known = (ids: readonly string[]) =>
    ids.flatMap((id): Participant[] => {
      const agent = agents.get(id);
      if (!agent || agent.archived) return [];
      const handle = written(agent.handle);
      // A handle that was deleted cannot be written.
      return [{ id, handle, agent, place: places.indexOf(id) }];
    });
  const all = known(session.agents);
  // The first one stands in for a lead who was archived, as in the engine.
  const lead = all.find(({ id }) => id === session.lead) ?? all[0];
  const others = known(places.filter((id) => !session.agents.includes(id)));
  return { all, lead, others };
}

function useParticipants(session: Session) {
  const agents = useAll("agents");
  return useMemo(() => {
    const found = participantsOf(session, agents);
    const handles = found.all.map(({ handle }) => handle.toLowerCase());
    return { ...found, handles: new Set(handles) };
  }, [agents, session]);
}

function Open({
  session,
  project,
  thread,
  name,
  closed,
  begins,
  ends,
  bar,
  buttons,
  foot,
  answered,
  turned = 0,
  actions,
  says,
  made,
  below,
}: TalkProps) {
  const line: Line = useMemo(
    () => ({ session: session.id, thread }),
    [session.id, thread],
  );
  const tabs = useMemo(() => ({ session: session.id }), [session.id]);
  const files = useMemo(() => filesIn(line, project.id), [line, project.id]);
  const conversation = useConversation(line);
  const shown = useShown(conversation);
  const unsent = useUnsent(line);
  const limits = useLimits();
  const units = useUnits(session.agents);
  const { all, lead, others, handles } = useParticipants(session);
  const log = useRef<LogHandle>(null);
  const field = useRef<ComposerHandle>(null);
  const toField = useCallback(() => field.current?.focus(), []);
  const [finder] = useState(
    () =>
      new TalkFinder(conversation, () => {
        const { current: it } = log;
        const box = it?.box();
        return it && box ? { box, toMessage: it.bring } : undefined;
      }),
  );
  const { phase, burst, waiting } = shown;
  const places = useAsksToRead(closed === undefined ? project : undefined);
  useSpoken(conversation);

  const isOpen = closed === undefined;
  const talk = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);
  /** The keyboard goes to a message that is on its way here. */
  const isShowing = useRef(false);
  const turns = useRef(0);
  /** The keyboard is here, or what had it here is gone. */
  const wasHere = useRef(false);
  useEffect(() => {
    const isTurn = turned > turns.current;
    turns.current = turned;
    const { activeElement } = document;
    const isHere = talk.current?.contains(activeElement) ?? false;
    const isLost = wasHere.current && activeElement === document.body;
    // What the user turned to can be a message, and the keyboard is on it. When
    // the field comes or goes by itself, it takes nothing from another tab.
    if (isTurn ? isHere : !isLost) return;
    // After the frame around it, which gives the keyboard to the screen.
    queueMicrotask(() => {
      if (isShowing.current) return;
      if (isOpen) field.current?.focus();
      // What is in the place of the field can have taken it.
      else if (!end.current?.contains(document.activeElement))
        log.current?.focus();
    });
  }, [turned, isOpen]);
  useWanted(line, async ({ id, place }) => {
    isShowing.current = true;
    try {
      if (await conversation.reach(place)) await log.current?.toMessage(id);
      else toast({ text: "Goober can't show this message right now." });
    } finally {
      isShowing.current = false;
    }
  });

  const send = useCallback(
    (text: string, skill?: SkillRef): boolean => {
      // The text stays in the field and is there again on the way back.
      if (!limitsChosen(limits, units)) return false;
      void outbox.send(line, text, conversation.messages(), skill);
      log.current?.toEnd();
      announce("Sent.");
      return true;
    },
    [limits, units, line, conversation],
  );
  // What a button says for the user is only text, however it begins.
  const say = useMemo(
    () => (isOpen ? (text: string) => send(text) : undefined),
    [isOpen, send],
  );
  const item = useCallback(
    (id: string) => (
      <MessageItem
        key={id}
        conversation={conversation}
        id={id}
        project={project.id}
        send={say}
        actions={actions}
        says={says}
        made={made}
        below={below}
      />
    ),
    [conversation, project.id, say, actions, says, made, below],
  );

  if (phase === "gone")
    return (
      <Empty>
        <p>What was said here isn't there any more.</p>
      </Empty>
    );

  const keyDown = (event: KeyboardEvent) => {
    // What ends something that is going on, in most apps on a Mac.
    if (event.key !== "." || !event.metaKey || !burst) return;
    event.preventDefault();
    stop(conversation, burst).catch((error) =>
      toast({ text: explainUndone("Not stopped.", error) }),
    );
  };
  const isEmpty = shown.chunks.length === 0 && waiting.length === 0;
  return (
    <Members value={handles}>
      <Files value={files}>
        <LinkQuestion>
          {/* biome-ignore lint/a11y/noStaticElementInteractions: a key for all of it. */}
          <div
            className="talk"
            data-phase={phase}
            onKeyDown={keyDown}
            onFocus={() => {
              wasHere.current = true;
            }}
            onBlur={({ target }) => {
              wasHere.current = !target.checkVisibility();
            }}
            ref={talk}
          >
            <FindHere finder={finder} />
            <Log
              ref={log}
              conversation={conversation}
              label={`What was said in ${name}`}
              item={item}
              begins={begins}
            >
              {phase === "ready" &&
                isEmpty &&
                unsent.length === 0 &&
                (isOpen && lead && thread === undefined ? (
                  <Untouched
                    session={session}
                    project={project}
                    all={all}
                    lead={lead}
                  />
                ) : (
                  <p className="soft log-empty">
                    Nothing has been said here yet.
                    {isOpen && lead && (
                      <WhoIsAsked line={line} all={all} lead={lead} />
                    )}
                  </p>
                ))}
              {phase === "trying" && (
                <p className="soft log-empty" role="status">
                  Goober can't read this conversation right now. It keeps
                  trying.
                </p>
              )}
              {ends}
              <Next
                conversation={conversation}
                participants={all}
                lead={lead}
              />
              {waiting.map((message, at) => (
                <Waiting
                  key={message.id}
                  line={line}
                  message={message}
                  number={at + 1}
                />
              ))}
              {unsent.map((each) => (
                <UnsentItem key={each.key} line={line} unsent={each} />
              ))}
            </Log>
            <div className="talk-end" ref={end}>
              <ToField value={toField}>
                <Going
                  conversation={conversation}
                  participants={all}
                  lead={lead}
                  isOpen={isOpen}
                />
                {bar}
                {places && !burst?.question && (
                  <ReadingQuestion project={project} places={places} />
                )}
                {isOpen && waiting.length > 0 && !burst && (
                  <LeftWaiting line={line} waiting={waiting} />
                )}
                {isOpen && (
                  <Notices
                    line={line}
                    conversation={conversation}
                    participants={all}
                    others={others}
                    lead={lead}
                    before={answered}
                    project={project.id}
                    toField={toField}
                  />
                )}
              </ToField>
              {isOpen ? (
                <Composer
                  ref={field}
                  line={line}
                  label={`Message ${name}`}
                  // A title can be a question, and then it reads badly in one.
                  hint={
                    thread === undefined ? undefined : "Reply in this thread"
                  }
                  participants={all}
                  others={others}
                  project={project}
                  place={tabs}
                  lead={lead}
                  send={send}
                  busy={burst !== undefined || waiting.length > 0}
                  buttons={buttons}
                  stop={
                    burst?.state === "running" &&
                    burst.waits_for_place === null && (
                      <ToField value={toField}>
                        <Answering
                          key={burst.id}
                          line={{ conversation, participants: all, lead }}
                          burst={burst}
                          isInRow
                        />
                      </ToField>
                    )
                  }
                  after={
                    <UsingPlans
                      participants={all}
                      conversation={conversation}
                    />
                  }
                />
              ) : (
                closed
              )}
              {foot}
            </div>
          </div>
        </LinkQuestion>
      </Files>
    </Members>
  );
}

interface Talkers {
  conversation: Conversation;
  participants: readonly Participant[];
  lead: Participant | undefined;
}

/** Who writes now, and who comes after that. */
function answering(
  { conversation, participants, lead }: Talkers,
  burst: Burst,
) {
  const replies = conversation.replies();
  const last = replies.at(-1);
  const asked = conversation.message(burst.message_id ?? "")?.message;
  return {
    last: last?.state === "streaming" ? last : undefined,
    next: stillToAnswer(
      written(asked?.body),
      participants,
      lead,
      replies.map(({ agent_id, body, state }) => ({
        agent: agent_id ?? "",
        // A mention counts once the reply has ended, and as one that was good.
        text: state === "complete" ? written(body) : null,
      })),
    ),
  };
}

/** The agent whose turn it is, until its reply has begun. */
function Next(line: Talkers) {
  const { burst } = useShown(line.conversation);
  if (burst?.state !== "running") return null;
  const {
    last,
    next: [first],
  } = answering(line, burst);
  return last || !first ? null : (
    <Soon key={first.id} agent={first.id} conversation={line.conversation} />
  );
}

/** What is going on in this line, or what the engine wants to know. */
function Going({ isOpen, ...line }: Talkers & { isOpen: boolean }) {
  const { conversation, participants } = line;
  const { burst } = useShown(conversation);
  if (!burst) return null;
  const find = (id: string | null) =>
    participants.find((each) => each.id === id);
  if (burst.state === "waiting" && burst.question) {
    const { question } = burst;
    return (
      <Asking
        key={question.id}
        conversation={conversation}
        burst={burst}
        question={question}
        who={find(question.agent_id)}
      />
    );
  }
  // Beside the button of the field, if there is one.
  if (isOpen && burst.waits_for_place === null) return null;
  return <Answering key={burst.id} line={line} burst={burst} />;
}

/** Who writes now and who comes next, with the way to stop them. */
export function Answering({
  line,
  burst,
  isInRow = false,
}: {
  line: Talkers;
  burst: Burst;
  /** Beside the button of the field. */
  isInRow?: boolean;
}) {
  const { conversation, participants } = line;
  const { last, next } = answering(line, burst);
  const hasBegun = useHasWords(conversation, last?.id ?? "");
  const find = (id: string | null) =>
    participants.find((each) => each.id === id);
  return (
    <Writing
      conversation={conversation}
      burst={burst}
      now={last && find(last.agent_id)}
      hasBegun={hasBegun}
      isReading={(last?.reading?.rounds ?? 0) > 0}
      next={next}
      waits={find(burst.waits_for_place)}
      isInRow={isInRow}
    />
  );
}

const NOBODY: ReadonlySet<string> = new Set();

/**
 * What is good to know before the next message goes out. There is room for one at
 * a time, and what is about the message that is being written comes first.
 */
function Notices({
  line,
  conversation,
  participants,
  others,
  lead,
  before = NOBODY,
  project,
  toField,
}: {
  line: Line;
  conversation: Conversation;
  participants: readonly Participant[];
  /** Agents who are not in the session. */
  others: readonly Participant[];
  lead: Participant | undefined;
  before: ReadonlySet<string> | undefined;
  project: string;
  toField: () => void;
}) {
  const { burst } = useShown(conversation);
  const text = useDraft(line);
  const joined = useJoined(line);
  const blind = useCantRead(
    line.session,
    participants,
    useRefusing(line.thread === undefined ? project : undefined),
  );
  const answered = new Set(before);
  let last: Message | undefined;
  let hasBegun = false;
  for (const message of conversation.messages()) {
    hasBegun = true;
    if (message.agent_id === null || message.body === null) continue;
    answered.add(message.agent_id);
    last = message;
  }
  const lastOne = participants.find(({ id }) => id === last?.agent_id);
  // What the reply says about itself is from when it began. The meter of the
  // agent is on the same screen, so this goes by the same reading.
  const use = readingOf(useReadings(line), lastOne?.id) ?? last?.context;
  const due = stillToAnswer(text, participants, lead);
  const strangers =
    text.trim() === ""
      ? []
      : newProviders(
          due,
          participants.filter(({ id }) => answered.has(id)),
        );
  const absent = outsiders(text, participants, others);
  if (strangers.length > 0)
    return <ProviderNotice who={strangers} project={project} />;
  if (absent.length > 0)
    return (
      <OutsideNotice
        who={absent}
        project={project}
        due={due}
        add={async ({ agent }) => {
          await join(line, agent);
          toField();
        }}
        hasRoom={participants.length < LIMITS.agents}
        // A thread begins with what was said before it.
        hasBegun={line.thread !== undefined || hasBegun}
      />
    );
  if (joined) return <JoinedNotice joined={joined} project={project} />;
  // A question comes first, and there is less to read beside it.
  if (blind.length > 0 && line.thread === undefined && !burst?.question)
    return <CantReadNotice session={line.session} who={blind} />;
  if (use?.nearly_full && lastOne)
    return (
      <NearlyFull
        use={use}
        name={plainName(lastOne.agent.name)}
        project={project}
      />
    );
  return null;
}

/** How much of a reply is read out by itself. The rest is in the page. */
const READ_OUT = 400;

/**
 * Says who answers and what, to somebody who does not see it. A reply is read
 * out once and when it is there, never in pieces.
 */
function useSpoken(conversation: Conversation): void {
  const agents = useAll("agents");
  const nameOf = useRef<(id: string | null) => string>(() => "");
  nameOf.current = (id) => written(agents.get(id ?? "")?.name) || "An agent";
  useEffect(() => {
    const open = new Set<string>();
    const look = () => {
      for (const message of conversation.replies())
        if (message.state === "streaming" && !open.has(message.id)) {
          open.add(message.id);
          announce(`${nameOf.current(message.agent_id)} is writing.`);
        }
      for (const id of open) {
        const message = conversation.message(id)?.message;
        if (message?.state === "streaming") continue;
        open.delete(id);
        if (message)
          announce(spoken(message, nameOf.current(message.agent_id)));
      }
    };
    look();
    return conversation.watch(look);
  }, [conversation]);
}

function spoken({ body, state }: Message, name: string): string {
  const text = written(body).trim();
  if (text === "") return `${name} did not answer.`;
  const said = state === "complete" ? "says" : "broke off after";
  if (text.length <= READ_OUT) return `${name} ${said}: ${text}`;
  const part = text.slice(0, READ_OUT).replace(/\s+\S*$/, "");
  return `${name} ${said}: ${part}. There is more in the conversation.`;
}
