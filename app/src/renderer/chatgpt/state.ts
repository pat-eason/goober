// The user's sign-in with ChatGPT, as the engine has it. No event tells when the
// browser is done, so it is asked again and again while a sign-in is under way,
// and otherwise when a screen that shows it opens and when the user comes back.
//
// The name of the account is all that a page ever learns about it. The address
// of the sign-in stays in the main process: see app/src/main/chatgpt/sign-in.ts.

import type { SignInState } from "@goober/protocol";
import { useEffect } from "react";
import { create } from "zustand";
import { call, useEngineStatus } from "../shell/engine.ts";

interface Look {
  /** What the engine said last. It stays until there is another answer. */
  found?: SignInState | "failed";
}

const useLook = create<Look>()(() => ({}));

/** How long after each answer, while the user is in the browser. */
const WAITING_MS = 700;
let round = 0;

/** Ask the engine. Resolves with what is known then. */
export async function lookForSignIn(): Promise<Look["found"]> {
  const mine = ++round;
  const found = await call("chatgpt.sign_in_state", {}).catch(
    () => "failed" as const,
  );
  if (mine === round) useLook.setState({ found });
  return useLook.getState().found;
}

/** Not asked at all before it is `needed`. */
export function useSignIn(needed: boolean): Look["found"] {
  const connected = useEngineStatus().state === "connected";
  const { found } = useLook();
  useEffect(() => {
    if (!connected || !needed) return;
    const again = () => void lookForSignIn();
    again();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [connected, needed]);
  const isWaiting =
    found !== undefined && found !== "failed" && found.phase === "waiting";
  useEffect(() => {
    if (!connected || !needed || !isWaiting) return;
    const timer = setInterval(() => void lookForSignIn(), WAITING_MS);
    return () => clearInterval(timer);
  }, [connected, needed, isWaiting]);
  return found;
}
