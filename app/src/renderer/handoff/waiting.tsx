// What was handed off to a tool that is at work, until that has it: all of the text, why
// it waits, and the way to take it back. It has the place of the page that it was sent
// from, because nothing else can be handed off from this plan meanwhile.

import type { HandoffSend, Session } from "@goober/protocol";
import { type ComponentProps, useEffect, useMemo, useRef } from "react";
import { cancelSend, sendNow } from "../review/send/send.ts";
import { NEEDS_A_WORD } from "../review/send/waits.tsx";
import { waitsFor } from "../review/words.ts";
import { Button, useAction } from "../settings/parts/parts.tsx";
import { nameOf } from "../tools/names.ts";
import { useRuns } from "../workarea/data/runs.ts";
import { BackIcon } from "../workarea/plan/everything.tsx";
import type { HandoffStep } from "../workarea/plan/parts.ts";
import { showView } from "../workarea/plan/view.ts";
import { BarBox, Does, Says } from "./bar.tsx";
import { briefs, useKept } from "./data/handoffs.ts";
import { piecesOf } from "./data/pieces.ts";
import { returnedIn, useSends, waitingIn } from "./data/sends.ts";
import { openBeside, showRun } from "./start.ts";
import { WholeText } from "./text.tsx";
import { HANDED_OFF, OPEN, PAGE, show, WAITING } from "./words.ts";

type PanelProps = ComponentProps<HandoffStep["Panel"]>;

export function WaitingPage({
  of: { send, run: then, text, plan_changed },
  session,
  back,
}: Pick<PanelProps, "session" | "back"> & { of: HandoffSend }) {
  const run = useRuns().get(then.id) ?? then;
  const { tool } = run;
  const { offered } = useKept(session.id);
  const pieces = useMemo(() => piecesOf(text ?? ""), [text]);
  const { busy, problem, run: act } = useAction();
  return (
    <div className="handoff" data-stage="waits">
      <header className="plan-header">
        <button type="button" className="plan-link plan-back" onClick={back}>
          <BackIcon />
          <span>{PAGE.back}</span>
        </button>
        <h2 tabIndex={-1}>{WAITING.title(tool)}</h2>
        <p className="plan-covers">{WAITING.lead}</p>
      </header>
      {/* Where it was before the click, so that nothing moves for that. */}
      <div className="handoff-sides">
        <div className="handoff-main">
          <WholeText pieces={pieces} />
        </div>
      </div>
      <BarBox>
        <Says title={`${waitsFor(send.reason, nameOf(tool))}.`}>
          {problem !== undefined && <p>{problem}</p>}
          {plan_changed && <p>{WAITING.planChanged}</p>}
          {offered && <p>{WAITING.next}</p>}
          <p>{OPEN.typed}</p>
        </Says>
        <Does>
          <Button
            weight="quiet"
            busy={busy}
            onClick={() => void act(() => cancelSend(send))}
          >
            {WAITING.back}
          </Button>
          <Button onClick={() => void showRun(run)}>{show(tool)}</Button>
          {NEEDS_A_WORD.includes(send.reason) && (
            <Button
              weight="main"
              busy={busy}
              onClick={() =>
                void act(async () => {
                  const { state } = await sendNow(send);
                  if (state === "sent") await openBeside(session.id, run, true);
                })
              }
            >
              {WAITING.now}
            </Button>
          )}
        </Does>
      </BarBox>
    </div>
  );
}

/**
 * The page of the text and the one of what waits take each other's place, and the
 * button that did it is gone with the first one. The keyboard goes on at what the bar
 * says then.
 */
export function useKeyboardAcross(isWaiting: boolean): void {
  const was = useRef(isWaiting);
  useEffect(() => {
    if (was.current === isWaiting) return;
    was.current = isWaiting;
    if (document.activeElement === document.body)
      document.querySelector<HTMLElement>(".handoff .handoff-says")?.focus();
  }, [isWaiting]);
}

/** The same in one line at the top of the plan. So it is seen without the page. */
export function WaitsHere({ session: { id } }: { session: Session }) {
  const sends = useSends(id);
  const { waits } = useKept(id);
  const waiting = waitingIn(sends);
  const returned = returnedIn(sends, waits);
  const it = waiting ?? returned;
  if (it === undefined) return null;
  const { send, run } = it;
  const name = nameOf(run.tool);
  const lead = (words: string) =>
    `${HANDED_OFF} ${words.charAt(0).toLowerCase()}${words.slice(1)}.`;
  return (
    <li data-does={waiting ? "waits" : "returned"}>
      {waiting
        ? lead(waitsFor(send.reason, name))
        : `${WAITING.returnedHere} ${WAITING.why(run.tool, send.reason)}`}{" "}
      <button
        type="button"
        className="plan-link"
        onClick={() => showView(id, "handoff")}
      >
        {waiting ? WAITING.see : WAITING.lookAgain}
      </button>
      {!waiting && (
        <>
          {" "}
          <button
            type="button"
            className="plan-link handoff-dismiss"
            onClick={() => briefs.change(id, { waits: undefined })}
          >
            {WAITING.dismiss}
          </button>
        </>
      )}
    </li>
  );
}
