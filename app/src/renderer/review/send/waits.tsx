// In the drawer, below the comments: what was sent and isn't with the tool, or may
// not be. It says why, and has the way on from there.

import type { ReviewList, ReviewSend } from "@goober/protocol";
import { HANDED_OFF } from "../../handoff/words.ts";
import { explain } from "../../nav/data/problems.ts";
import { toast } from "../../settings/parts/messages.ts";
import { Button } from "../../settings/parts/parts.tsx";
import { SOME_TOOL } from "../words.ts";
import { askToSend, askToSendText, type Where } from "./asking.ts";
import { cancelSend, sendNow, showTerminal } from "./send.ts";
import { backWords, LOOK, unheardWords, WAITS, waitingWords } from "./words.ts";
import "./send.css";

const say = (error: unknown) => toast({ text: explain(error) });

/** After these it goes only when the user says so again. */
export const NEEDS_A_WORD: readonly unknown[] = [
  "interrupted",
  "run_ended",
  "reopened",
  "not_taken",
];

/** Only the user can end these, and only where the tool runs. */
const NEEDS_A_LOOK: readonly unknown[] = [
  "needs_you",
  "errored",
  "background_work",
  "background_unknown",
];

const isUnheard = ({ state, reason }: ReviewSend): boolean =>
  state === "sent" && reason === "run_ended";

/** What it is called when it has no comments. */
const textOf = ({ source }: ReviewSend): string | undefined =>
  source === "handoff" ? HANDED_OFF : undefined;

/** The comments that are still as the send has left them. */
const inIt = ({ comments }: ReviewList, { id }: ReviewSend): number =>
  comments.filter(({ send_id, state }) => send_id === id && state !== "done")
    .length;

/**
 * It came back, and nobody has done anything about it yet. After a restart comments
 * are only drafts again. This one was sent to a conversation that the tool has left,
 * which the user may not know.
 */
const isBack = (list: ReviewList, it: ReviewSend): boolean =>
  it.state === "returned_to_draft" &&
  (it.note !== null ||
    (it.reason === "conversation_changed" && inIt(list, it) > 0));

/** Those that the user has something to do about, or may want to stop. */
export const openIn = (list: ReviewList): ReviewSend[] =>
  list.sends.filter(
    (it) =>
      it.state === "queued" ||
      isBack(list, it) ||
      (isUnheard(it) && inIt(list, it) > 0),
  );

export function Waits({
  send,
  list,
  where,
  who = SOME_TOOL,
}: {
  send: ReviewSend;
  list: ReviewList;
  where: Where;
  /** What the tool is called that gets it. */
  who: string | undefined;
}) {
  const count = inIt(list, send);
  const back = () => cancelSend(send).catch(say);
  const { note } = send;
  if (send.state === "returned_to_draft" && note === null)
    return (
      <Box words={backWords(count, send.reason, who)}>
        <Button onClick={() => void askToSend(where).catch(say)}>
          {WAITS.lookAgain}
        </Button>
      </Box>
    );
  if (send.state === "returned_to_draft")
    return (
      <Box words={backWords(0, send.reason, who)}>
        <Button
          onClick={() =>
            askToSendText(where, WAITS.note, note ?? "", () => cancelSend(send))
          }
        >
          {WAITS.lookAgain}
        </Button>
        <Button weight="quiet" onClick={() => void back()}>
          {WAITS.delete}
        </Button>
      </Box>
    );
  if (isUnheard(send))
    return (
      <Box words={unheardWords(count, who)}>
        <Button
          onClick={() =>
            void cancelSend(send)
              .then(() => askToSend(where))
              .catch(say)
          }
        >
          {WAITS.back}
        </Button>
      </Box>
    );
  return (
    <Box words={waitingWords(count, send.reason, who, textOf(send))}>
      {NEEDS_A_WORD.includes(send.reason) && (
        <Button onClick={() => void sendNow(send).catch(say)}>
          {WAITS.now}
        </Button>
      )}
      {NEEDS_A_LOOK.includes(send.reason) && (
        <Button onClick={() => showTerminal(send.run_id)}>{LOOK.open}</Button>
      )}
      <Button weight="quiet" onClick={() => void back()}>
        {WAITS.cancel}
      </Button>
    </Box>
  );
}

const Box = ({
  words,
  children,
}: {
  words: string;
  children: React.ReactNode;
}) => (
  <div className="review-waits" role="status">
    <p>{words}</p>
    <div className="buttons">{children}</div>
  </div>
);
