// Signing in with ChatGPT, below its row: first what the user has to know, then
// the button that opens the browser, and then the wait for the answer from there.
// The page never has the address, and it learns only how the sign-in ended.

import type { SignInState } from "@goober/protocol";
import { useCallback, useEffect, useRef, useState } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { useSetting } from "../nav/data/workspace.ts";
import { choosePlan, SWITCHES } from "../providers/place-facts.ts";
import { PLAN_KINDS } from "../providers/place-words.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { Notice } from "./notice.tsx";
import { lookForSignIn } from "./state.ts";
import { howItEnded, whyNot } from "./words.ts";

const askForNotice = () => call("chatgpt.sign_in_notice", {});

/** The engine takes each ticket once, and only for half an hour. */
export function useNotice() {
  return useAnswer(useCallback(askForNotice, []));
}

export function SignInPanel({
  state,
  close,
}: {
  state: SignInState | undefined;
  /** The user has changed their mind. */
  close: () => void;
}) {
  const { answer, again } = useNotice();
  const { busy, problem, run } = useAction();
  const isOn = useSetting(SWITCHES.chatgpt) ?? true;
  const [refused, setRefused] = useState<string>();
  /** An older attempt says nothing here. */
  const [tried, setTried] = useState(false);
  const first = useRef<HTMLButtonElement>(null);
  const isWaiting = state?.phase === "waiting";
  const isKnown = answer.state !== "asking";
  // Each part of it begins with the one button that leads on.
  // biome-ignore lint/correctness/useExhaustiveDependencies: another part is another button.
  useEffect(() => first.current?.focus(), [isWaiting, isKnown]);

  const cancel = () =>
    run(async () => {
      await call("chatgpt.sign_in_cancel", {});
      await lookForSignIn();
      close();
    });
  if (isWaiting)
    return (
      <>
        <p role="status">
          Waiting for your answer in the browser. This goes on by itself after
          that.
        </p>
        <div className="buttons">
          <Button ref={first} busy={busy} onClick={() => void cancel()}>
            Cancel
          </Button>
        </div>
        {problem !== undefined && <Problem>{problem}</Problem>}
      </>
    );
  if (answer.state === "asking") return <p aria-busy="true" />;
  if (answer.state === "failed")
    return (
      <>
        <Problem>{answer.problem}</Problem>
        <div className="buttons">
          <Button ref={first} onClick={again}>
            Try again
          </Button>
          <Button weight="quiet" onClick={close}>
            Cancel
          </Button>
        </div>
      </>
    );
  const { ticket } = answer.value;
  const open = () => {
    setRefused(undefined);
    setTried(true);
    void run(async () => {
      // Whoever has stopped using it before wants it again. No sign-in begins
      // without that.
      if (!isOn) await choosePlan("chatgpt", true);
      // The main process opens it only shortly after a click.
      const said = await window.goober.chatgptSignIn(ticket);
      if ("error" in said) setRefused(whyNot(said.error));
      await lookForSignIn();
      again();
    });
  };
  const ended = tried && state ? howItEnded(state) : undefined;
  const wrong = problem ?? refused ?? ended;
  return (
    <>
      <p className="note">
        It works with {PLAN_KINDS.chatgpt}. Goober learns the name of the
        account, and keeps the sign-in in the Mac Keychain.
      </p>
      <Notice notice={answer.value} />
      {wrong !== undefined && <Problem>{wrong}</Problem>}
      <div className="buttons">
        <Button ref={first} weight="main" busy={busy} onClick={open}>
          Continue in the browser
        </Button>
        <Button weight="quiet" onClick={close}>
          Cancel
        </Button>
      </div>
    </>
  );
}
