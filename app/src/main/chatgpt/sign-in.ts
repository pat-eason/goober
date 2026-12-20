// Signing in with ChatGPT, on the side of the main process.
//
// The engine answers `chatgpt.sign_in_start` with the address for the browser.
// It holds the attempt's `state` and `nonce`, so it stays here: a page may not
// call the method (it is reserved in ipc.ts), it asks through a channel of its
// own after a click, and it is told only `waiting` or a code. The address is
// opened only when it is OpenAI's sign-in page, and is never logged.

import type { Method, Outcome } from "@goober/protocol";

/** Where the browser may be sent: exactly this origin and path. */
export const AUTHORIZE_ORIGIN = "https://auth.openai.com";
export const AUTHORIZE_PATH = "/api/accounts/authorize";

/** What a page learns of a sign-in that it asked for. */
export type SignInAnswer = { state: "waiting" } | { error: string };

/** What this needs of the connection to the engine. */
export interface Engine {
  invoke(method: Method, params: object): Promise<Outcome>;
}

/** A ticket of the notice, as the engine makes them. */
const TICKET = /^[0-9a-f]{64}$/;

/** A code that may be shown, as the engine's own checks have it. */
const CODE = /^[a-z0-9_.-]{1,64}$/;

/** Whether `address` is OpenAI's sign-in page and nothing else. */
export function isSignInAddress(address: string): boolean {
  if (!URL.canParse(address)) return false;
  const url = new URL(address);
  return (
    url.origin === AUTHORIZE_ORIGIN &&
    url.protocol === "https:" &&
    url.pathname === AUTHORIZE_PATH &&
    url.username === "" &&
    url.password === "" &&
    url.hash === "" &&
    url.search.length > 1 &&
    // The text as written, not only as the parser read it.
    address.startsWith(`${AUTHORIZE_ORIGIN}${AUTHORIZE_PATH}?`)
  );
}

/**
 * Start a sign-in with the notice's ticket and open the browser. The caller has
 * checked that the user clicked.
 */
export async function startSignIn(
  engine: Engine,
  ticket: unknown,
  open: (address: string) => void,
): Promise<SignInAnswer> {
  if (typeof ticket !== "string" || !TICKET.test(ticket))
    return { error: "bad_request" };
  const outcome = await engine.invoke("chatgpt.sign_in_start", { ticket });
  if ("error" in outcome) {
    const code = outcome.error.code;
    return { error: CODE.test(code) ? code : "unknown" };
  }
  const answer = outcome.result as { address?: unknown } | null;
  const address = answer?.address;
  if (typeof address !== "string" || !isSignInAddress(address)) {
    // Nothing is opened, and the window in the engine is closed again.
    await engine.invoke("chatgpt.sign_in_cancel", {});
    return { error: "chatgpt_address_refused" };
  }
  open(address);
  return { state: "waiting" };
}
