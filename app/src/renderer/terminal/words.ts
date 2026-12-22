// What a terminal that does not go on says, in words for the user.

import type { Terminal } from "@goober/protocol";
import { explainCode } from "../nav/data/problems.ts";
import type { ViewState } from "./emulator/view.ts";

export interface Note {
  text: string;
  /**
   * What the user can do about it here. `resume` lets the rest of the output
   * come, and `retry` looks at the terminal again.
   */
  offer?: "resume" | "retry";
  /** There is nothing left in it, so closing it ends nothing. */
  over?: boolean;
}

const REFUSED: Record<string, string> = {
  terminal_in_use: "This terminal is in use by another window of Goober.",
  terminal_not_found: "This terminal isn't there any more.",
  too_many_requests:
    "So many terminals are open that Goober can't show another one. Close one first.",
  too_many_views:
    "So many terminals are open that Goober can't show another one. Close one first.",
  no_stream: "Goober can't show terminals right now.",
  stream_stalled: "Goober can't show terminals right now.",
};

/** Undefined while there is nothing to say: it runs, or is about to. */
export function noteOn(
  view: ViewState,
  terminal: Terminal | undefined,
  finishing: boolean,
): Note | undefined {
  if (terminal?.state === "lost")
    return {
      text: "Goober's engine stopped, and what ran here ended with it.",
      over: true,
    };
  switch (view.is) {
    case "opening":
      return undefined;
    case "live":
      return finishing
        ? {
            text: "The program has finished. Its output is paused, so you haven't seen all of it.",
            offer: "resume",
          }
        : undefined;
    case "finished":
      return { text: howItEnded(terminal), over: true };
    case "lost":
      return {
        text: "Goober isn't connected to its engine right now. This goes on by itself when it is.",
      };
    case "refused":
      // Then the engine ended too, which had its screen. It may have been the
      // reason, so the exit status says nothing about the program.
      if (view.code === "terminal_not_found" && terminal?.state === "exited")
        return {
          text: "What ran here has ended, and its screen is gone.",
          over: true,
        };
      return {
        text: REFUSED[view.code] ?? explainCode(view.code),
        ...(view.code === "terminal_not_found"
          ? { over: true }
          : { offer: "retry" as const }),
      };
  }
}

function howItEnded(terminal: Terminal | undefined): string {
  // The end of the output can be here before the event that says how it ended.
  if (terminal === undefined || terminal.state === "running") return "Ended.";
  const { exit_code } = terminal;
  if (exit_code === null) return "Ended by a signal.";
  return exit_code === 0 ? "Ended." : `Ended with exit status ${exit_code}.`;
}

const UNTYPED: Record<string, string> = {
  input_stalled:
    "The program isn't reading, so what you typed may not have arrived.",
  terminal_in_use: "Another window of Goober is using this terminal.",
};

/** Undefined when the terminal itself says it already. */
export function untyped(code: string): string | undefined {
  if (code === "terminal_ended" || code === "terminal_not_found")
    return undefined;
  return UNTYPED[code] ?? `Not typed. ${explainCode(code)}`;
}
