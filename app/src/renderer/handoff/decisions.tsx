// What nobody has decided yet, above what a coding tool gets. It says so and leads
// there, and keeps nothing from starting.

import type { Decision, Session } from "@goober/protocol";
import { marked, written } from "../identifiers/names.tsx";
import { goTo, placeOf } from "../nav/places.ts";
import { AfterReading } from "../reading/ask.tsx";
import { openMessage } from "../search/go.ts";
import { useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { useOpenDecisions } from "./data/decisions.ts";
import { DECISIONS } from "./words.ts";

export function OpenDecisions({
  session: { id, project_id },
  tool,
}: {
  session: Session;
  /** Undefined when there is none that could start. */
  tool: string | undefined;
}) {
  const open = useOpenDecisions(project_id, id) ?? [];
  if (open.length === 0) return null;
  return (
    <section className="handoff-open" aria-label={DECISIONS.title(open.length)}>
      <p>
        <b>{DECISIONS.title(open.length)}</b> {DECISIONS.told(tool)}
      </p>
      <ul>
        {open.map((each) => (
          <li key={each.id}>
            <Question of={each} />
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Leads to the message that asked, where it can be answered. */
function Question({
  of: {
    question,
    message_id: message,
    session_id: session,
    thread_id: thread,
    after_reading,
  },
}: {
  of: Decision;
}) {
  const { busy, problem, run } = useAction();
  const words = <bdi>{marked(written(question))}</bdi>;
  const mark = after_reading && (
    <span className="soft">
      {" "}
      <AfterReading />
    </span>
  );
  if (session === null)
    return (
      <>
        {words}
        {mark}
      </>
    );
  return (
    <>
      <button
        type="button"
        className="plan-link"
        aria-disabled={busy || undefined}
        onClick={() =>
          void run(async () => {
            if (message === null)
              goTo(placeOf.thread(session, thread ?? undefined));
            else
              openMessage((await call("message.get", { id: message })).value);
          })
        }
      >
        {words}
      </button>
      {mark}
      {problem !== undefined && ` ${problem}`}
    </>
  );
}
