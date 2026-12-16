import type { Kept, TextPurge } from "@goober/protocol";
import { type ReactNode, useState } from "react";
import { Confirm } from "./confirm.tsx";
import { Deleted, OUT_OF_REACH } from "./delete-text.tsx";
import { forgetMessages } from "./messages.ts";
import { About, Button, Problem, Row, useAction } from "./parts.tsx";

const counted = (count: number, one: string, many: string) =>
  `${count.toLocaleString("en")} ${count === 1 ? one : many}`;

/** What was written in sessions, in the words of a list. */
const written = ({ messages, titles, briefs }: Kept): string[] => [
  counted(messages, "message", "messages"),
  counted(
    titles,
    "title of a session or thread",
    "titles of sessions and threads",
  ),
  counted(briefs, "instruction to a coding run", "instructions to coding runs"),
];

/** What a deletion left alone, in numbers of the engine's. */
export interface Remains {
  projects?: number;
  said: Kept;
}

/**
 * Deletes for good what something that was put away is called, at the end of
 * its page. It asks first. Once that is done, the same row says so and can show
 * again what was kept.
 */
export function PurgeRow({
  purged,
  row,
  done,
  blocked,
  title,
  action,
  purge,
  children,
}: {
  /** Whether its name is gone already. */
  purged: boolean;
  /** Before it is done. */
  row: { name: string; note: string };
  /** After that. `kept` comes before the numbers, and `repeats` after them. */
  done: {
    name: string;
    note: string;
    said: string;
    kept: string;
    repeats: string;
  };
  /** Why it can't be done yet. The row says this instead of having a button. */
  blocked?: ReactNode;
  title: string;
  action: string;
  purge: () => Promise<TextPurge & { remains: Remains }>;
  /** What goes and what stays. */
  children: ReactNode;
}) {
  const [asking, setAsking] = useState(false);
  const [result, setResult] = useState<TextPurge & { remains: Remains }>();
  const { busy, problem, run } = useAction();
  const job = async () => {
    setResult(await purge());
    // The one about putting it away has its name, and an Undo that can't work
    // any more.
    forgetMessages();
  };
  const stopped = !purged && blocked !== undefined;
  const { name, note } = purged ? done : row;
  return (
    <>
      <Row
        end={
          stopped ? undefined : (
            <Button
              busy={busy}
              onClick={() => (purged ? void run(job) : setAsking(true))}
            >
              {purged ? "Show what was kept" : "Delete"}
            </Button>
          )
        }
      >
        <About name={name} note={stopped ? blocked : note} />
        {problem !== undefined && <Problem>{problem}</Problem>}
      </Row>
      {result && (
        <div className="card">
          <div className="stack">
            <Deleted result={result} again={job}>
              {done.said}
            </Deleted>
            <div>
              <p>{done.kept}</p>
              <ul className="kept">
                {result.remains.projects !== undefined && (
                  <li>
                    {counted(
                      result.remains.projects,
                      "project with a name of its own",
                      "projects with names of their own",
                    )}
                  </li>
                )}
                {written(result.remains.said).map((each) => (
                  <li key={each}>{each}</li>
                ))}
              </ul>
              <p className="note">{done.repeats}</p>
            </div>
          </div>
        </div>
      )}
      {asking && (
        <Confirm
          title={title}
          action={action}
          run={job}
          close={() => setAsking(false)}
        >
          {children}
          <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
        </Confirm>
      )}
    </>
  );
}
