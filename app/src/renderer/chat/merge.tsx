// What came out of a thread, as plain text: the words that Goober puts above it
// for the agents, and what the user has confirmed. Nothing of it is read as
// Markdown, because the words on top say where the quoted text begins and ends.

import type { MergeNotice, StoredText } from "@goober/protocol";
import { written } from "../identifiers/names.tsx";
import { Plain } from "./text/text.tsx";

export function MergeText({
  merge: { notice, mode, messages },
  body,
}: {
  merge: MergeNotice;
  body: StoredText | null;
}) {
  const text = written(body);
  return (
    <div className="merge" data-mode={mode}>
      <p className="as-written soft" dir="auto">
        <Plain>{notice}</Plain>
      </p>
      {text !== "" && (
        <p className="as-written" dir="auto">
          <Plain>{text}</Plain>
        </p>
      )}
      {mode === "full" && (
        <p className="note">
          It stands for{" "}
          {messages === 1 ? "the one message" : `all ${messages} messages`} of
          the thread. They are still in the thread.
        </p>
      )}
    </div>
  );
}
