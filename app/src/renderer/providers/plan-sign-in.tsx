// The sign-in of the coding tool itself, in a terminal below its row. The tool
// asks and the tool keeps the answer. Goober runs one command of its own after a
// click, shows what the tool prints, and then asks it once more whether it is
// signed in.

import { CLAUDE_SIGN_IN } from "@goober/protocol";
import { useCallback, useEffect, useState } from "react";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { closeTerminal, runInTerminal, useTerminal } from "../terminal/data.ts";
import { TerminalPane } from "../terminal/pane.tsx";
import { nameOf, OTHER_FOLDER, PLAN_TOOLS } from "../tools/names.ts";
import { lookForPlan } from "./claude-plan.ts";

const TOOL = nameOf(PLAN_TOOLS.claude_plan);

/** Those that a page shows. The rest was left, and nobody sees how it goes on. */
const shown = new Set<string>();

const end = (id: string): void => {
  // It can have ended by itself, and then there is nothing to say.
  void closeTerminal(id).catch(() => undefined);
};

/** Ends with the page that shows it, and once the tool is signed in. */
export function usePlanSignIn(isReady: boolean, over: () => void) {
  const [id, setId] = useState<string>();
  useEffect(() => {
    if (id === undefined) return;
    shown.add(id);
    return () => {
      shown.delete(id);
      // React can take a page away and bring it back at once.
      setTimeout(() => !shown.has(id) && end(id));
    };
  }, [id]);
  const close = useCallback(() => {
    setId(undefined);
    over();
  }, [over]);
  useEffect(() => {
    if (isReady && id !== undefined) close();
  }, [isReady, id, close]);
  const start = async () => setId(await runInTerminal(CLAUDE_SIGN_IN));
  return {
    start,
    panel: id !== undefined && (
      <SignIn key={id} terminal={id} again={start} close={close} />
    ),
  };
}

function SignIn({
  terminal,
  again,
  close,
}: {
  terminal: string;
  again: () => Promise<void>;
  close: () => void;
}) {
  const it = useTerminal(terminal);
  const hasEnded = it !== undefined && it.state !== "running";
  const isDone = it?.state === "exited" && it.exit_code === 0;
  /** The tool was asked after it had ended. */
  const [asked, setAsked] = useState(false);
  const { busy, run } = useAction();
  useEffect(() => {
    if (hasEnded) void lookForPlan().then(() => setAsked(true));
  }, [hasEnded]);
  return (
    <>
      <p className="note">
        {TOOL} asks you itself, here and in your browser. Goober only learns
        whether it is signed in, and with which plan.
      </p>
      <div className="sign-in-terminal">
        <TerminalPane
          id={terminal}
          name={`Sign in to ${TOOL}`}
          shown
          turned={1}
        />
      </div>
      {isDone && asked && (
        <Problem>
          {TOOL} is done, and Goober still finds no plan. If your terminal sets{" "}
          {OTHER_FOLDER}, sign in from a new window without it. An API key works
          too.
        </Problem>
      )}
      <div className="buttons">
        {hasEnded && asked && (
          <Button busy={busy} onClick={() => void run(again)}>
            Sign in again
          </Button>
        )}
        <Button weight={hasEnded ? "quiet" : "second"} onClick={close}>
          Cancel
        </Button>
      </div>
    </>
  );
}
