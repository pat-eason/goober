// What the settings say about the user's plans beside what setup says: whether
// agents may use one, who does, and the way out of that again.

import type { SignInState } from "@goober/protocol";
import { Notice } from "../chatgpt/notice.tsx";
import { useNotice } from "../chatgpt/sign-in.tsx";
import { lookForSignIn } from "../chatgpt/state.ts";
import { explainUndone } from "../nav/data/problems.ts";
import { useAll } from "../nav/data/workspace.ts";
import { choosePlan } from "../providers/place-facts.ts";
import { type InRow, nameId } from "../providers/place-rows.tsx";
import { STORES } from "../providers/place-words.ts";
import type { Facts } from "../providers/places.ts";
import { call } from "../shell/engine.ts";
import { toast } from "./parts/messages.ts";
import { Button, useAction } from "./parts/parts.tsx";
import { type PlanId, yourPlan } from "./providers.ts";
import { users } from "./users.ts";

/** The keyboard was on a button that is gone. */
const toRow = (plan: PlanId) =>
  requestAnimationFrame(() =>
    document
      .querySelector<HTMLElement>(`[data-place="${plan}"] .place-end button`)
      ?.focus(),
  );

function StopUsing({ plan }: { plan: PlanId }) {
  const { busy, run } = useAction();
  const stop = async () => {
    try {
      await choosePlan(plan, false);
      toast({
        text: `Agents don't use ${yourPlan(plan)} any more.`,
        undo: () => choosePlan(plan, true),
      });
      toRow(plan);
    } catch (error) {
      toast({ text: explainUndone("Nothing was changed.", error) });
    }
  };
  return (
    <Button
      weight="quiet"
      busy={busy}
      aria-describedby={nameId(plan)}
      onClick={() => void run(stop)}
    >
      Stop using it
    </Button>
  );
}

function SignOut() {
  const { busy, run } = useAction();
  const end = async () => {
    try {
      // What came of it is said in the row, for as long as it is so.
      await call("chatgpt.sign_out", {});
    } catch (error) {
      toast({ text: explainUndone("", error) });
    }
    await lookForSignIn();
    toRow("chatgpt");
  };
  return (
    <Button
      weight="quiet"
      busy={busy}
      aria-describedby={nameId("chatgpt")}
      onClick={() => void run(end)}
    >
      Sign out
    </Button>
  );
}

/** Whoever has another agent for it can stop using a plan without a worry. */
function Users({ plan }: { plan: PlanId }) {
  const agents = [...useAll("agents").values()].filter(
    ({ provider, archived }) => provider === plan && !archived,
  );
  return agents.length > 0 && <p className="note">{users(agents)}</p>;
}

/**
 * The same sentences as before the sign-in. What OpenAI's settings say can be
 * changed at any time, so they are here for as long as somebody can use it.
 */
function AboutChatGpt({ state }: { state: SignInState | undefined }) {
  const { answer } = useNotice();
  const says = [state?.signed_out?.text, state?.notice];
  return (
    <>
      {says.map(
        (text) =>
          text && (
            <p key={text} role="status">
              {text}
            </p>
          ),
      )}
      <Users plan="chatgpt" />
      {answer.state === "answered" && (
        <div className="note">
          <Notice notice={answer.value} />
        </div>
      )}
    </>
  );
}

/** The sign-in is still somewhere, whether or not anybody can use it. */
const hasSignIn = (facts: Facts, state: SignInState | undefined): boolean => {
  const { chatgpt } = facts;
  return (
    chatgpt.is === "ready" ||
    (chatgpt.is === "away" && chatgpt.why === "again") ||
    state?.signed_out?.cleared === false ||
    Boolean(state?.notice)
  );
};

const IN_USE = <span className="soft">In use</span>;

/** What each of the two plans has in its row, beside what it has in setup. */
export function planRows(
  facts: Facts,
  state: SignInState | undefined,
): Record<PlanId, InRow> {
  const { claude_plan: claude, chatgpt } = facts;
  return {
    claude_plan: {
      ...(claude.chosen && claude.is === "ready" && { end: IN_USE }),
      more: claude.chosen && claude.is !== "looking" && (
        <StopUsing plan="claude_plan" />
      ),
      panel: claude.is === "ready" && (
        <>
          <Users plan="claude_plan" />
          <p className="note">{STORES}</p>
        </>
      ),
    },
    chatgpt: {
      ...(chatgpt.chosen && chatgpt.is === "ready" && { end: IN_USE }),
      more: (
        <>
          {chatgpt.chosen && <StopUsing plan="chatgpt" />}
          {hasSignIn(facts, state) && <SignOut />}
        </>
      ),
      panel: <AboutChatGpt state={state} />,
    },
  };
}
