// The way to have an agent compare the plan with what was said. It costs money, so
// it says how much before anybody is asked, and that nothing changes by itself.

import type { Session, TaskCheck } from "@goober/protocol";
import { type ReactNode, useRef, useSyncExternalStore } from "react";
import { Amount } from "../chat/cost.tsx";
import { Skeleton } from "../chat/thinking.tsx";
import { plainName } from "../identifiers/names.tsx";
import {
  explainAside,
  explainCode,
  explainUndone,
  hasCode,
} from "../nav/data/problems.ts";
import { sessionsSettled, useAll } from "../nav/data/workspace.ts";
import { Button, Problem } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { Checks } from "./data/checking.ts";
import { focusIn } from "./focus.ts";
import { CHECK, SUGGESTION } from "./words.ts";

const checks = new Checks({
  // It is asked once, so not before the engine knows that the session is open.
  preview: async (params) => {
    await sessionsSettled();
    return call("tasks.check.preview", params);
  },
  check: (params) => call("tasks.check", params),
  codeOf: (error) =>
    hasCode(error, "price_changed") ? "price_changed" : undefined,
});

export function Compare({ session: { id } }: { session: Session }) {
  const box = useRef<HTMLDivElement>(null);
  const agents = useAll("agents");
  const now = useSyncExternalStore(checks.watch, () => checks.of(id));
  const nameOf = (agent: string | null) =>
    plainName(agents.get(agent ?? "")?.name, "An agent");
  /** What was pressed is gone, and the keyboard goes to no button that costs. */
  const stay = () =>
    focusIn(box.current?.parentElement ?? null, ".compare[tabindex]");
  let text: ReactNode;
  let action: ReactNode;
  let closes: string | undefined = CHECK.close;
  switch (now?.step) {
    case undefined:
      closes = undefined;
      action = (
        <Button
          weight="quiet"
          onClick={() => {
            void checks.look(id);
            stay();
          }}
        >
          {CHECK.ask}
        </Button>
      );
      break;
    case "looking":
      text = <p className="task-soft">{CHECK.looking}</p>;
      closes = CHECK.notNow;
      break;
    case "asking": {
      const { agent_id: agent, micro_usd: micro, on_plan } = now.preview;
      if (agent === null) {
        text = <p>{CHECK.nobody}</p>;
        break;
      }
      closes = CHECK.notNow;
      text = (
        <>
          <p>{CHECK.what(nameOf(agent))}</p>
          {now.isDearer && <p role="status">{CHECK.dearer}</p>}
        </>
      );
      action = (
        <Button
          // Another amount is another question.
          key={on_plan ? "plan" : micro}
          onClick={({ detail }) => {
            if (detail > 1) return;
            void checks.go(id);
            stay();
          }}
        >
          <span>
            {CHECK.go(nameOf(agent))}
            {on_plan ? (
              ` (${CHECK.onPlan})`
            ) : micro === null ? (
              `. ${CHECK.unknown}`
            ) : (
              <>
                {" "}
                (<Amount micro={micro} isMost /> {CHECK.atMost})
              </>
            )}
          </span>
        </Button>
      );
      break;
    }
    case "comparing":
      text = (
        <>
          <p role="status">{CHECK.isGoingOn(nameOf(now.agent))}</p>
          <Skeleton lines={2} />
        </>
      );
      closes = undefined;
      break;
    case "over":
      text = (
        <p role="status">{told(now.result, nameOf(now.result.agent_id))}</p>
      );
      break;
    case "failed":
      text = (
        <Problem>
          {explainUndone(CHECK.notDone, now.error, (error) =>
            explainAside(error, nameOf(now.agent), CHECK.orLater),
          )}
        </Problem>
      );
      break;
  }
  return (
    <div ref={box} className="compare" data-step={now?.step} tabIndex={-1}>
      {text}
      {(action || closes) && (
        <div className="buttons">
          {action}
          {closes && (
            <Button
              weight="quiet"
              onClick={() => {
                checks.close(id);
                focusIn(box.current, "button");
              }}
            >
              {closes}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

/** What came of it. The suggestions themselves are above, with all the others. */
function told({ complete, counts, problem }: TaskCheck, name: string): string {
  if (!complete)
    return [CHECK.brokeOff(name), problem && explainCode(problem.code)]
      .filter(Boolean)
      .join(" ");
  const { suggested, repeated, skipped, over } = counts;
  if (suggested + repeated + skipped + over === 0) return CHECK.isRight(name);
  return [
    suggested > 0
      ? CHECK.isFound(name, suggested)
      : `${SUGGESTION.nothingNew(name)}.`,
    skipped > 0 && SUGGESTION.unread(skipped),
    over > 0 && SUGGESTION.noRoom(over),
  ]
    .filter(Boolean)
    .join(" ");
}
