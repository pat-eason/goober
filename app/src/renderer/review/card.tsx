// A comment below its lines, when nobody writes in it. It says in words how it
// stands: whether the lines are still what they were, and then whether it was sent.
// What a tool has got can't be changed any more, so one that was sent is answered
// with another comment.

import type { ReviewSend } from "@goober/protocol";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { unhidden } from "../shell/hidden.ts";
import { type Item, textOf } from "./data/items.ts";
import { markDone, pad, takeAway } from "./data/reviews.ts";
import {
  CARD,
  commentOn,
  linesOf,
  linesSaid,
  NO_QUOTE,
  noteOnLines,
  SOME_TOOL,
  stateOf,
} from "./words.ts";

/** What goes wrong with a click is said where all of that is said. */
const say = (job: Promise<unknown>): void =>
  void job.catch((error) => toast({ text: explain(error) }));

export function CommentCard({
  item,
  folder,
  send,
  who = SOME_TOOL,
  followUp,
  back,
}: {
  item: Item;
  folder: string;
  /** The last one that it was in. */
  send: ReviewSend | undefined;
  /** What the coding tool is called that has it, or is to get it. */
  who: string | undefined;
  /** Write another one about the same lines. */
  followUp: () => void;
  back: () => void;
}) {
  const { place, comment, writing } = item;
  // Until the engine has it, it is what it is going to be there.
  const state = comment?.state ?? "draft";
  const note = comment && state !== "done" ? noteOnLines(comment) : undefined;
  const { quote } = comment ?? writing ?? {};
  const done = (is: boolean) => {
    if (comment) say(markDone(comment.id, is));
    back();
  };
  return (
    <article
      className="comment"
      data-state={state}
      aria-label={commentOn(place)}
    >
      <p className="comment-head">
        {note && <strong>{note}</strong>}
        <span>{linesOf(place)}</span>
        <span className="comment-state">{stateOf({ state }, send, who)}</span>
      </p>
      {note && quote != null && (
        <div className="comment-was">
          <p>{linesSaid(place)}</p>
          <pre className="code">{unhidden(quote, "\t\n")}</pre>
        </div>
      )}
      <p className="comment-text">{unhidden(textOf(item), "\t\n")}</p>
      {quote === null && <p className="comment-note">{NO_QUOTE}</p>}
      {comment && state !== "queued" && (
        <div className="comment-acts">
          {state === "draft" && (
            <Button weight="quiet" onClick={() => pad.edit(folder, comment)}>
              {CARD.edit}
            </Button>
          )}
          {state === "done" && (
            <Button weight="quiet" onClick={() => done(false)}>
              {CARD.reopen}
            </Button>
          )}
          {(state === "sent" || state === "answered") && (
            <>
              <Button weight="quiet" onClick={() => done(true)}>
                {CARD.done}
                <span className="view-key" aria-hidden="true">
                  D
                </span>
              </Button>
              <Button weight="quiet" onClick={followUp}>
                {CARD.followUp}
              </Button>
            </>
          )}
          <Button
            weight="quiet"
            onClick={() => {
              const isSent = send?.state === "sent";
              say(takeAway(comment, folder, isSent ? who : undefined));
              back();
            }}
          >
            {CARD.delete}
          </Button>
        </div>
      )}
    </article>
  );
}
