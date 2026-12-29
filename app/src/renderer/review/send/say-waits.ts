import type { ReviewSent, Versioned } from "@goober/protocol";
import { listen } from "../../nav/data/workspace.ts";
import { toast } from "../../settings/parts/messages.ts";
import { SENT } from "./words.ts";

/**
 * Say that it waits, for as long as that is so. When it goes while somebody can
 * still read that, they read that it has gone.
 */
export function sayItWaits(
  { seq, value }: Versioned<ReviewSent>,
  who: string,
): void {
  const { id, reason } = value.send;
  const dismiss = toast({ text: SENT.waits(who, reason) });
  const stop = listen((message) => {
    // The events that the answer already has in it can come after the answer.
    const isNews =
      message.push === "event" && message.entity_id === id && message.seq > seq;
    // An engine that was started again sends nothing that waited before.
    if (!isNews && message.push !== "subscribed") return;
    stop();
    const hasGone = isNews && message.kind === "review_send.sent";
    if (dismiss() && hasGone) toast({ text: SENT.now(who) });
  });
}
