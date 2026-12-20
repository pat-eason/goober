import type { TextPurge } from "@goober/protocol";
import { type ReactNode, useState } from "react";
import { explainBlock } from "../../nav/data/problems.ts";
import { Confirm } from "./confirm.tsx";
import { forgetMessages } from "./messages.ts";
import { Button, Problem, useAction } from "./parts.tsx";

/** What no deletion reaches. Said every time before there is no way back. */
export const OUT_OF_REACH =
  "It can't reach Time Machine backups, snapshots of the disk, or text already sent to a provider. A backup that Goober made of its own database goes as well, and with it the way back to the version before.";

/**
 * Whether a deletion is done. The engine goes on by itself when it isn't, and
 * asking for the same deletion again tells how far it is.
 */
export function Deleted({
  result,
  again,
  children,
}: {
  result: TextPurge;
  again: () => Promise<unknown>;
  children: ReactNode;
}) {
  const { busy, problem, run } = useAction();
  if (result.finished) return <p role="status">{children}</p>;
  return (
    <div className="stack" role="status">
      <p>
        Not finished yet, because {explainBlock(result.blocked_by)}. Nothing
        shows it any more, and Goober keeps trying.
      </p>
      <div className="buttons">
        <Button busy={busy} onClick={() => void run(again)}>
          Look again
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

/** A button that deletes a text for good, and what came of it. */
export function DeleteText({
  label,
  title,
  action,
  purge,
  children,
}: {
  label: string;
  title: string;
  action: string;
  purge: () => Promise<TextPurge>;
  /** What goes and what stays. */
  children: ReactNode;
}) {
  const [asking, setAsking] = useState(false);
  const [result, setResult] = useState<TextPurge>();
  const job = async () => {
    setResult(await purge());
    forgetMessages();
  };
  return (
    <>
      <div className="buttons">
        <Button weight="quiet" onClick={() => setAsking(true)}>
          {label}
        </Button>
      </div>
      {result && (
        <Deleted result={result} again={job}>
          Deleted for good, with every earlier version.
        </Deleted>
      )}
      {asking && (
        <Confirm
          title={title}
          action={action}
          run={job}
          close={() => setAsking(false)}
        >
          {children}
        </Confirm>
      )}
    </>
  );
}
