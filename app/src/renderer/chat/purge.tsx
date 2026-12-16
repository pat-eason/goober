// Deleting what was said, for good: the question before it, and what is still
// there afterwards, as the engine has counted it.

import type { ChatPurge, TextCopy } from "@goober/protocol";
import { useState } from "react";
import { Confirm } from "../settings/parts/confirm.tsx";
import { Deleted, OUT_OF_REACH } from "../settings/parts/delete-text.tsx";
import { forgetMessages } from "../settings/parts/messages.ts";
import { About, Button, Row } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { outbox } from "./data/talk.ts";

/** What can be made from a conversation and repeat it. One, and several. */
const COPIES: Record<string, readonly [string, string]> = {
  recap: ["recap of a thread", "recaps of threads"],
  merge: ["thread that came back in full", "threads that came back in full"],
  handoff: ["note for another session", "notes for other sessions"],
  brief: ["instruction to a coding run", "instructions to coding runs"],
};
const OTHER = ["other text", "other texts"] as const;

function counted(copies: readonly TextCopy[]): string[] {
  const kinds = Map.groupBy(copies, ({ kind }) =>
    Object.hasOwn(COPIES, kind) ? kind : "",
  );
  return [...kinds].map(([kind, { length }]) => {
    const [one, several] = COPIES[kind] ?? OTHER;
    return `${length} ${length === 1 ? one : several}`;
  });
}

/** What came of it. `what` is what the engine has deleted. */
export function Purged({
  result,
  what,
  again,
  close,
}: {
  result: ChatPurge;
  what: string;
  again: () => Promise<unknown>;
  close?: () => void;
}) {
  const { copies } = result;
  return (
    <div className="card" data-purged>
      <div className="stack">
        <Deleted result={result} again={again}>
          {what}
        </Deleted>
        {copies.length === 0 ? (
          <p className="note">
            Goober knows of no other text that was made from it.
          </p>
        ) : (
          <div>
            <p>These were made from it, can repeat it, and are still here:</p>
            <ul className="kept">
              {counted(copies).map((each) => (
                <li key={each}>{each}</li>
              ))}
            </ul>
          </div>
        )}
      </div>
      {close && (
        <Button weight="quiet" onClick={close}>
          Close
        </Button>
      )}
    </div>
  );
}

/** Of one message. `close` is told what came of it, if it was done. */
export function PurgeMessage({
  id,
  close,
  done,
}: {
  id: string;
  close: () => void;
  done: (result: ChatPurge) => void;
}) {
  return (
    <Confirm
      title="Delete what this message says?"
      action="Delete it for good"
      run={async () => {
        done((await call("message.purge", { id })).value);
        forgetMessages();
      }}
      close={close}
    >
      <p>
        What goes: the text of this message, here and in every thread that
        begins with it. Agents see a placeholder in its place from now on.
      </p>
      <p>
        What stays: that there was a message, who wrote it, when, and what it
        cost. So does everything that was made from it, such as a recap, and
        what others said about it. Goober counts what it knows of once this is
        done.
      </p>
      <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
    </Confirm>
  );
}

/** Of everything in a session, with its threads and their titles. */
export function PurgeSession({ id, name }: { id: string; name: string }) {
  const [asking, setAsking] = useState(false);
  const [result, setResult] = useState<ChatPurge>();
  const job = async () => {
    const { value } = await call("session.purge", { id });
    outbox.forget(id);
    setResult(value);
    forgetMessages();
  };
  return (
    <>
      <Row end={<Button onClick={() => setAsking(true)}>Delete</Button>}>
        <About
          name="Delete everything said here"
          note="For good, with its threads and all titles. The session itself stays."
        />
      </Row>
      {result && (
        <Purged
          result={result}
          what="Everything said in this session is deleted for good, with its title and those of its threads."
          again={job}
        />
      )}
      {asking && (
        <Confirm
          title={`Delete everything said in ${name}?`}
          action="Delete it all for good"
          run={job}
          close={() => setAsking(false)}
        >
          <p>
            What goes: the text of every message in this session and its
            threads, their titles, and what you were still writing here. Agents
            see placeholders from now on.
          </p>
          <p>
            What stays: the session itself, with who wrote when and what it
            cost. What you say about yourself in Settings, and texts that were
            made from this session and are elsewhere. Goober counts those once
            this is done.
          </p>
          <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
        </Confirm>
      )}
    </>
  );
}
