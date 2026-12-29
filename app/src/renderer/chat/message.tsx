// One message in a conversation, and those that are not in it yet.

import type { DecisionNotice, Message, SkillRef } from "@goober/protocol";
import { memo, type ReactNode, useId, useState } from "react";
import { GoOnNow } from "../decisions/goes-on.tsx";
import { Notice, useIsAbove } from "../decisions/notice.tsx";
import { TOLD_ABOVE } from "../decisions/words.ts";
import { AppAvatar, Avatar, OwnAvatar } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { explainCode, hasCode, Refusal } from "../nav/data/problems.ts";
import { useAll, useProfile } from "../nav/data/workspace.ts";
import { CopyButton } from "../settings/parts/copy.tsx";
import { announce } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { Icon, Logo } from "../shell/icons.tsx";
import { BranchIcon } from "../threads/names.tsx";
import { isForPlan, ReplyCost } from "./cost.tsx";
import type { Conversation, Line, View } from "./data/conversation.ts";
import type { Unsent } from "./data/outbox.ts";
import {
  outbox,
  useAsks,
  useDayBefore,
  useIdBefore,
  useIsLast,
  useIsRecent,
  useMessage,
  useWaits,
} from "./data/talk.ts";
import { Day } from "./day.tsx";
import { EndNote } from "./ends.tsx";
import { MergeText } from "./merge.tsx";
import { PurgeMessage } from "./purge.tsx";
import { ReadLine } from "./read-line.tsx";
import { ReviewText } from "./review.tsx";
import { AsWritten, SkillChip, SkillName } from "./skills/chip.tsx";
import { choose } from "./skills/data.ts";
import { copiedPlain, copiedText } from "./text/copied.ts";
import { AlwaysAsk } from "./text/link.tsx";
import { Text } from "./text/text.tsx";
import { Skeleton, Thinking } from "./thinking.tsx";

const time = new Intl.DateTimeFormat("en", { timeStyle: "short" });
const full = new Intl.DateTimeFormat("en", {
  dateStyle: "medium",
  timeStyle: "short",
});

/** What other parts of the app put beside and below a message. */
export interface Extras {
  /** Buttons, between the one that copies and the one that deletes. */
  actions?: ((message: Message) => ReactNode) | undefined;
  /**
   * What an agent has said, when some of that is shown in another way than as a
   * text. `whole` is all of it as a text, and `made` goes right after its words.
   */
  says?:
    | ((
        message: Message,
        text: string,
        whole: ReactNode,
        made: ReactNode,
      ) => ReactNode)
    | undefined;
  /**
   * What it has made besides. It is what the reply was for, so it comes after the
   * words and before anything that it asks of the user.
   */
  made?: ((message: Message) => ReactNode) | undefined;
  /** Below what it says, such as a thread that branches off there. */
  below?: ((message: Message) => ReactNode) | undefined;
}

export interface MessageProps extends Extras {
  conversation: Conversation;
  id: string;
  /** The project, for a new session in it. */
  project: string;
  /** Undefined when nothing can be sent here. */
  send: ((text: string) => void) | undefined;
}

export const MessageItem = memo(function MessageItem(props: MessageProps) {
  const { conversation, id } = props;
  const view = useMessage(conversation, id);
  const before = useDayBefore(conversation, id);
  if (!view) return null;
  return (
    <>
      <Day of={view.message.created_at} after={before} />
      <Shown {...props} view={view} />
    </>
  );
});

/**
 * What Goober tells the agents of a decision: that alone when all of it is in the
 * message above, or else `here`. Not around the message, which stays the same one
 * when its text is deleted: what is left of it is said in a dialog in there.
 */
function Told({
  conversation,
  message: { id, session_id },
  of,
  above,
  here,
}: {
  conversation: Conversation;
  message: Message;
  of: DecisionNotice;
  above?: ReactNode;
  here?: ReactNode;
}) {
  const before = useIdBefore(conversation, id);
  const told = useMessage(conversation, before ?? "")?.message.decision;
  return useIsAbove(of, session_id, before, told) ? above : here;
}

function Shown({ view, ...props }: MessageProps & { view: View }) {
  const { message, blocks, text } = view;
  const { id, author, agent_id, body, state, note } = message;
  const { actions, says, below } = props;
  const made = props.made?.(message);
  const told = message.decision && {
    conversation: props.conversation,
    message,
    of: message.decision,
  };
  const heading = useId();
  const agents = useAll("agents");
  const agent = agents.get(agent_id ?? "");
  const waits = useWaits(props.conversation, agent_id);
  const asks = useAsks(props.conversation, id);
  const isLast = useIsLast(props.conversation, id);
  // With what it was when the dialog opened, which can change that.
  const [asking, setAsking] = useState<"there" | "gone">();
  if (note !== null) return <Note message={message} view={view} />;
  const isStreaming = state === "streaming";
  // Not the stored text: that of a reply comes only when it is over.
  const some = text !== undefined && text.trim() !== "";
  const isReview = message.kind === "review" && typeof body === "object";
  const whole = isReview ? (
    <ReviewText text={written(body)} />
  ) : (
    blocks &&
    blocks.length > 0 && (
      <Text
        blocks={blocks}
        first={
          message.skill && {
            word: `/${message.skill.skill.name}`,
            shown: <SkillChip message={id} of={message.skill} />,
          }
        }
      />
    )
  );
  /** Then what it has made is among what it says. */
  const isPutIn =
    says !== undefined &&
    author === "agent" &&
    text !== undefined &&
    body !== "purged" &&
    !message.merge &&
    !told;
  const hasRead = (message.reading?.rounds ?? 0) > 0;
  return (
    <article
      className="message"
      data-message={id}
      data-author={author}
      data-state={state}
      data-agent={agent_id ?? undefined}
      aria-labelledby={heading}
      tabIndex={-1}
    >
      <header>
        {author === "agent" ? (
          <Avatar
            name={written(agent?.name)}
            place={[...agents.keys()].indexOf(agent_id ?? "")}
          />
        ) : message.merge ? (
          <AppAvatar>
            <BranchIcon />
          </AppAvatar>
        ) : author === "user" ? (
          <Own />
        ) : (
          <AppAvatar>
            <Logo />
          </AppAvatar>
        )}
        <h2 id={heading}>
          <Author message={message} />
          <time
            className="unseen"
            dateTime={new Date(message.created_at).toISOString()}
          >
            , {full.format(message.created_at)}
          </time>
        </h2>
        {author === "agent" && <span className="message-kind">Agent</span>}
        <span className="note message-time" aria-hidden="true">
          {time.format(message.created_at)}
        </span>
        {told && (
          <Told
            {...told}
            above={
              <span className="note">
                {told.of.goes_on_with === null
                  ? TOLD_ABOVE.only
                  : TOLD_ABOVE.goesOn(
                      plainName(agents.get(told.of.goes_on_with)?.name),
                    )}
              </span>
            }
          />
        )}
        {isStreaming &&
          (some ? (
            <span className="note">is writing</span>
          ) : (
            <Thinking
              since={message.created_at}
              at={
                asks ? "asks" : waits ? "in line" : hasRead ? "reads" : "thinks"
              }
            />
          ))}
        {message.cost && (some || !isForPlan(message.cost)) && (
          <span className="note message-cost">
            <ReplyCost cost={message.cost} />
          </span>
        )}
        <div className="message-actions">
          {!isStreaming && some && (
            <CopyButton
              label="Copy this message"
              what={() =>
                message.merge || isReview
                  ? copiedPlain(written(body))
                  : copiedText(blocks ?? [])
              }
            />
          )}
          {actions?.(message)}
          {body === "purged" && (
            <Button weight="quiet" onClick={() => setAsking("gone")}>
              What was made from it
            </Button>
          )}
          {/* Last and apart, where no hand gets to on its way to another. */}
          {!isStreaming && body !== null && body !== "purged" && (
            <Button
              weight="quiet"
              aria-label="Delete this message"
              title="Delete this message"
              data-deletes=""
              onClick={() => setAsking("there")}
            >
              <BinIcon />
            </Button>
          )}
        </div>
      </header>
      {body !== "purged" && <ReadLine message={message} />}
      <AlwaysAsk value={message.after_reading === true}>
        {body === "purged" ? (
          <p>
            <span className="purged">
              What was said here was deleted for good.
            </span>
          </p>
        ) : message.merge ? (
          <MergeText
            merge={message.merge}
            body={body}
            session={message.session_id}
            thread={message.thread_id ?? undefined}
          />
        ) : told ? (
          <Told {...told} here={<Notice of={told.of} />} />
        ) : isPutIn ? (
          says(message, text, whole, made)
        ) : (
          whole
        )}
      </AlwaysAsk>
      {!isPutIn && made}
      {/* Nothing moves while it is the user's turn. */}
      {isStreaming && !some && !asks && <Skeleton />}
      {!isStreaming && (
        <Ended
          {...props}
          message={message}
          some={some}
          handle={agent?.archived === false ? written(agent.handle) : ""}
          name={plainName(agent?.name)}
        />
      )}
      {told && isLast && <GoOnNow of={told.of} message={id} />}
      {below?.(message)}
      {asking && (
        <PurgeMessage
          id={id}
          session={message.session_id}
          gone={asking === "gone"}
          close={() => setAsking(undefined)}
        />
      )}
    </article>
  );
}

/** The offers to go on are for the last exchange. Later they help nobody. */
function Ended({
  conversation,
  id,
  project,
  send,
  message,
  some,
  handle,
  name,
}: MessageProps & {
  message: Message;
  some: boolean;
  handle: string;
  name: string;
}) {
  const recent = useIsRecent(conversation, id);
  if (message.end === null) return null;
  const ask =
    recent && send && handle !== ""
      ? (text: string) => send(`@${handle} ${text}`)
      : undefined;
  return (
    <EndNote
      message={message}
      name={name}
      some={some}
      project={project}
      ask={ask}
    />
  );
}

/**
 * An agent that has been asked, before its reply has begun. It looks like the
 * reply will, so that takes its place without a jump.
 */
export function Soon({
  agent,
  conversation,
}: {
  agent: string;
  conversation: Conversation;
}) {
  const agents = useAll("agents");
  const waits = useWaits(conversation, agent);
  const [since] = useState(Date.now);
  const name = agents.get(agent)?.name;
  return (
    <div className="message" data-soon={agent}>
      <header>
        <Avatar
          name={written(name)}
          place={[...agents.keys()].indexOf(agent)}
        />
        <h2>
          <Name of={name} />
        </h2>
        <span className="message-kind">Agent</span>
        <span className="note message-time" aria-hidden="true">
          {time.format(since)}
        </span>
        <Thinking since={since} at={waits ? "in line" : "thinks"} />
      </header>
      <Skeleton />
    </div>
  );
}

function Own() {
  const { name, call_me } = useProfile();
  return <OwnAvatar name={written(call_me) || written(name)} />;
}

function Author({ message }: { message: Message }): ReactNode {
  const agents = useAll("agents");
  const { author, agent_id, via_assistant } = message;
  if (author === "agent") return <Name of={agents.get(agent_id ?? "")?.name} />;
  if (author === "assistant") return "Assistant";
  if (author === "system") return "Goober";
  return via_assistant ? "You, through the assistant" : "You";
}

/** Something that the app says in between. */
function Note({ message, view }: { message: Message; view: View }) {
  const { id, note, body } = message;
  return (
    <article
      className="message message-note"
      data-message={id}
      data-note={note}
      aria-label="From Goober"
      tabIndex={-1}
    >
      {note === "profile" ? (
        <p>The agents here were told what you have changed about yourself.</p>
      ) : body === "purged" ? (
        <p className="purged">This was deleted for good.</p>
      ) : (
        view.blocks && <Text blocks={view.blocks} />
      )}
    </article>
  );
}

export const BinIcon = () => (
  <Icon>
    <path d="M3 4.500h10M6.500 4.500V3h3v1.500M4.500 4.500l.6 8.500h5.800l.6-8.500" />
  </Icon>
);

/** With the engine, and no agent has seen it. It can still be taken back. */
export function Waiting({
  line,
  message,
  number,
}: {
  line: Line;
  message: Message;
  /** 1 for the next one. */
  number: number;
}) {
  const { id, body, skill } = message;
  const { busy, problem, run } = useAction();
  const text = written(body);
  const takeBack = async () => {
    try {
      await call("message.purge", { id });
    } catch (error) {
      if (!hasCode(error, "session_busy")) throw error;
      throw new Refusal("Its turn has come, so it can't be taken back now.");
    }
    backToField(line, text, skill?.skill);
    announce("The message is back in the field.");
  };
  return (
    <div className="message message-waiting" data-queued={id}>
      <header>
        <Own />
        <h2>You</h2>
        <span className="note">
          {number === 1 ? "waits for its turn" : `waits, number ${number}`}
        </span>
        <div className="message-actions">
          <Button weight="quiet" busy={busy} onClick={() => void run(takeBack)}>
            Take back
          </Button>
        </div>
      </header>
      <p className="as-written" dir="auto">
        <AsWritten
          text={text}
          chip={skill && <SkillChip message={id} of={skill} />}
        />
      </p>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

/** With the skill that went along, if several have the name that is in it. */
function backToField(line: Line, text: string, skill: SkillRef | undefined) {
  if (skill && !outbox.hasWritten(line)) choose(line, skill);
  outbox.addToDraft(line, text);
}

/** Not confirmed by the engine. See data/outbox.ts. */
export function UnsentItem({ line, unsent }: { line: Line; unsent: Unsent }) {
  const { key, text, state, code, skill } = unsent;
  const { busy, run } = useAction();
  return (
    <div className="message message-unsent" data-unsent={state}>
      <header>
        <Own />
        <h2>You</h2>
        <span className="note">
          {state === "failed" ? "not sent" : "on its way"}
        </span>
      </header>
      <p className="as-written" dir="auto">
        <AsWritten
          text={text}
          chip={skill && <SkillName name={skill.name} />}
        />
      </p>
      {state === "unsure" && (
        <p className="soft" role="status">
          The connection was lost. Goober looks whether this has arrived as soon
          as there is one again.
        </p>
      )}
      {state === "failed" && (
        <>
          <Problem>
            {code === "connection_lost" || code === "lost"
              ? "The connection was lost, and this did not arrive."
              : `Not sent. ${explainCode(code ?? "internal")}`}
          </Problem>
          <div className="buttons">
            <Button
              busy={busy}
              onClick={() => void run(() => outbox.again(line, key))}
            >
              Send again
            </Button>
            <Button
              weight="quiet"
              onClick={() => {
                backToField(line, text, skill);
                outbox.discard(line, key);
              }}
            >
              Edit
            </Button>
            <Button weight="quiet" onClick={() => outbox.discard(line, key)}>
              Discard
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
