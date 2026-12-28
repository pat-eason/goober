// What a message shows in place of the question at its end: the question itself
// with everything that can be answered, right where it was asked.
//
// Only the engine says that a message asks something. A text that only looks like
// it stays a text, and so does everything that the user has written.

import type { DecisionBlock, Message, Project } from "@goober/protocol";
import { type ReactNode, useMemo } from "react";
import { Markdown } from "../chat/text/markdown.ts";
import { Coded, Text } from "../chat/text/text.tsx";
import { Skeleton } from "../chat/thinking.tsx";
import { plainName } from "../identifiers/names.tsx";
import { useOne } from "../nav/data/workspace.ts";
import { useDecisionBlock } from "../tasks/data/blocks.ts";
import { useIsComing } from "../tasks/under.tsx";
import { DecisionCard } from "./card.tsx";
import { useDecision } from "./data/decisions.ts";
import { type Asked, partQuestion } from "./data/text.ts";
import { BELOW, CARD } from "./words.ts";
import "./decisions.css";

export function MessageWithDecision({
  message,
  text,
  made,
  children,
}: {
  message: Message;
  /** With what has come of it since. */
  text: string;
  /** What it has made besides. Its words stand before that. */
  made: ReactNode;
  /** All of the text and what it has made, for when it asks nothing. */
  children: ReactNode;
}): ReactNode {
  const block = useDecisionBlock(message);
  const session = useOne("sessions", message.session_id);
  const project = useOne("projects", session?.project_id ?? "");
  const agent = useOne("agents", message.agent_id ?? "");
  const isComing = useIsComing(message) && project?.decisions_suggest === true;
  const isRead = block !== undefined && READ.has(block.outcome);
  // One that broke off asks nothing. What there is of it can be read all the same.
  const brokeOff = message.end !== null;
  const mayAsk = isRead || (!block && (isComing || brokeOff));
  const parted = mayAsk ? partQuestion(text) : undefined;
  const before = parted?.before;
  const blocks = useMemo(
    () =>
      before === undefined
        ? undefined
        : new Markdown().append(before).end().blocks,
    [before],
  );
  // Beside a question with tasks the other one says why neither was taken.
  if (!project || block?.outcome === "two_kinds") return children;
  if (!block && !parted) return children;
  return (
    <>
      {blocks === undefined ? (
        children
      ) : (
        <>
          {blocks.length > 0 && <Text blocks={blocks} />}
          {made}
        </>
      )}
      {block ? (
        <Below block={block} asked={parted} project={project} />
      ) : brokeOff ? (
        parted && <AsText of={parted} />
      ) : (
        <div className="decision decision-coming">
          <p className="soft">
            {CARD.isComing(plainName(agent?.name, "An agent"))}
          </p>
          <Skeleton lines={2} />
        </div>
      )}
    </>
  );
}

/** Those whose question is shown as one, also where nobody can answer it here. */
const READ: ReadonlySet<DecisionBlock["outcome"]> = new Set([
  "raised",
  "repeated",
  "project_full",
  "agent_full",
  "agent_waits",
  "unreadable",
]);

function Below({
  block: { message_id, outcome, says, decision, other_answers },
  asked,
  project,
}: {
  block: DecisionBlock;
  /** As the agent wrote it. */
  asked: Asked | undefined;
  project: Project;
}) {
  if (decision === null)
    return (
      <>
        {asked && <AsText of={asked} />}
        <p className="under-line soft">
          {says}. {BELOW.answerInChat}
        </p>
      </>
    );
  return (
    <>
      <Known
        id={decision.id}
        isAgain={outcome === "repeated"}
        message={message_id}
        project={project}
      />
      {outcome === "repeated" && (
        <div className="decision-again soft">
          <p>{says}.</p>
          {other_answers.length > 0 && (
            <>
              <p>{BELOW.other}</p>
              <Answers of={other_answers} />
            </>
          )}
        </div>
      )}
    </>
  );
}

const AsText = ({ of: { question, answers, take } }: { of: Asked }) => (
  <div className="decision decision-text">
    <p>
      <Coded>{question}</Coded>
    </p>
    {answers.length > 0 && <Answers of={answers} />}
    {take !== undefined && (
      <p className="soft">
        {BELOW.would} <Coded>{take}</Coded>
      </p>
    )}
  </div>
);

/** As text: nobody can choose one of these. By number one can write about them. */
const Answers = ({ of }: { of: readonly string[] }) => (
  <ol>
    {of.map((answer, at) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: they never change.
      <li key={at}>
        <Coded>{answer}</Coded>
      </li>
    ))}
  </ol>
);

function Known({
  id,
  isAgain,
  message,
  project,
}: {
  id: string;
  isAgain: boolean;
  message: string;
  project: Project;
}) {
  const decision = useDecision(id);
  if (decision === undefined)
    return (
      <div className="decision decision-coming">
        <Skeleton lines={2} />
      </div>
    );
  return (
    <DecisionCard
      decision={decision}
      isOpen={project.state === "open"}
      place={message}
      isFolded={isAgain}
    />
  );
}
