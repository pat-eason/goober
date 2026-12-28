// Why a sign-in with ChatGPT came to nothing, in words for the user. What the
// engine has a sentence for is shown as it is: see docs/CHATGPT.md.

import type { SignInState } from "@goober/protocol";
import { explainCode } from "../nav/data/problems.ts";

const NOBODY = "so nobody is signed in";
const NOT_FINISHED = `Something in OpenAI's answer wasn't right, ${NOBODY}. Try again.`;

/** OpenAI's page about what an account does with what is sent to it. */
export const DATA_CONTROLS =
  "https://help.openai.com/en/articles/7730893-data-controls-in-chatgpt";
/** The link to it, after the engine's sentence about training. */
export const OPT_OUT = "How to opt out";

const FAILED: Readonly<Record<string, string>> = {
  chatgpt_listener:
    "Goober couldn't get ready for the answer from your browser. Try again.",
  chatgpt_timed_out:
    "No answer came from your browser in five minutes, so Goober stopped waiting.",
  chatgpt_denied: `You said no at ChatGPT, ${NOBODY}.`,
  chatgpt_provider_error: `ChatGPT sent back an error, ${NOBODY}. Try again.`,
  chatgpt_token_refused: `OpenAI didn't finish the sign-in, ${NOBODY}. Try again.`,
  chatgpt_unreachable: "Goober couldn't reach OpenAI. Are you online?",
  chatgpt_unanswered: `OpenAI didn't answer in time, ${NOBODY}. Try again.`,
  chatgpt_scope_missing: `OpenAI didn't let Goober use the plan of this account, ${NOBODY}. Is it an account with a plan?`,
  chatgpt_account_changed:
    "That is another account than before, so nothing was changed. Sign out first to use another one.",
  chatgpt_keychain: explainCode("keychain"),
  chatgpt_address_refused:
    "The address for the sign-in wasn't one of OpenAI's, so Goober didn't open it.",
  chatgpt_notice_not_shown:
    "This was open for a while. Read it once more, and go on.",
};

/** A code of OpenAI's that may be shown. Anything else is only "unknown". */
const CODE = /^[a-z0-9_.-]{1,64}$/;

/** What the button came to. */
export function whyNot(code: string, theirs: string | null = null): string {
  const text = Object.hasOwn(FAILED, code)
    ? FAILED[code]
    : /^(chatgpt|id_token)_/.test(code)
      ? NOT_FINISHED
      : explainCode(code);
  if (theirs === null) return text ?? NOT_FINISHED;
  return `${text} OpenAI calls the reason "${CODE.test(theirs) ? theirs : "unknown"}".`;
}

/** Why the last one ended without an account. Undefined when the user ended it. */
export const howItEnded = (state: SignInState): string | undefined =>
  state.error === null || state.error === "chatgpt_cancelled"
    ? undefined
    : whyNot(state.error, state.provider_code);
