// The page's side of the engine: its status, calls, the event log, terminals.

import type { Outcome } from "@goober/protocol";
import { create } from "zustand";
import type {
  Delivery,
  EngineStatus,
  GooberApi,
  TerminalPortMessage,
} from "../../preload/api.ts";
import type { Calls, KnownMethod } from "../../preload/calls.ts";

declare global {
  interface Window {
    readonly goober: GooberApi;
  }
}

const useStatus = create<EngineStatus>()(() => ({ state: "connecting" }));
window.goober.onStatus((status) => useStatus.setState(status, true));

export const useEngineStatus = (): EngineStatus => useStatus();

/** `code` is for programs and `message` for people. See docs/PROTOCOL.md. */
export class EngineError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

/** Call a method of the engine. Rejects with an [`EngineError`]. */
export async function call<M extends KnownMethod>(
  method: M,
  params: Calls[M]["params"],
): Promise<Calls[M]["result"]> {
  const outcome: Outcome = await window.goober.invoke(method, params);
  if ("error" in outcome)
    throw new EngineError(outcome.error.code, outcome.error.message);
  return outcome.result as Calls[M]["result"];
}

/** Follow the event log. See `GooberApi.subscribe`. */
export const follow = (
  sinceSeq: number,
  handler: (message: Delivery) => void,
): (() => void) => window.goober.subscribe(sinceSeq, handler);

/**
 * The same, and what the page asks to watch is told here and nowhere else. Only
 * one part of the page can have that, and hands it to whoever asks: see `listen`
 * in nav/data/workspace.ts.
 */
export const hear = (
  sinceSeq: number,
  handler: (message: Delivery) => void,
): (() => void) => window.goober.subscribe(sinceSeq, handler, true);

/**
 * Look at a terminal, with `credit` bytes of live output to begin with. The
 * port's messages are `TerminalMessage`, which says what to do with them.
 */
export function openTerminal(
  terminal: string,
  credit: number,
): Promise<MessagePort> {
  return new Promise((resolve) => {
    const receive = (event: MessageEvent<TerminalPortMessage | undefined>) => {
      const [port] = event.ports;
      if (event.source !== window || port === undefined) return;
      if (event.data?.goober !== "terminal-port") return;
      if (event.data.terminal !== terminal) return;
      window.removeEventListener("message", receive);
      event.stopImmediatePropagation();
      resolve(port);
    };
    window.addEventListener("message", receive);
    window.goober.terminalPort(terminal, credit);
  });
}
