// What the setup of a workspace printed, and how it ended. The engine makes no
// event for output, so the log is asked for again while the setup runs. It is
// never put into an event, a message or anything that is stored.

import type { Project, SetupFailure } from "@goober/protocol";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { explain } from "../nav/data/problems.ts";
import { Button, Problem } from "../settings/parts/parts.tsx";
import { useEngineStatus } from "../shell/engine.ts";
import { readSetupLog } from "./data.ts";
import { endOf, plainLog } from "./log-text.ts";
import { counted } from "./words.ts";

/** Often enough to follow it, and seldom enough for a command that says nothing. */
const AGAIN_MS = 500;

/** More than fits on any screen. Laying out a megabyte takes long. */
const LINES = 500;

export interface SetupOutput {
  /** Undefined until the first answer. */
  text: string | undefined;
  failure: SetupFailure | null;
  /** Git could never make the folder, and the text is what git said. */
  unmade: boolean;
  problem: string | undefined;
}

const NOTHING: SetupOutput = {
  text: undefined,
  failure: null,
  unmade: false,
  problem: undefined,
};

/**
 * All of the log of a workspace, for as long as it is on the screen.
 *
 * It is read from the start whenever the engine says something about the
 * workspace, and not only for another state: an attempt can fail so fast that
 * this window sees one failure after the other and nothing in between.
 */
export function useSetupLog(workspace: Project["workspace"]): SetupOutput {
  const [output, setOutput] = useState(NOTHING);
  const connected = useEngineStatus().state === "connected";
  useEffect(() => {
    if (!connected) return;
    const { id, state } = workspace;
    let wanted = true;
    let timer: ReturnType<typeof setTimeout>;
    let text = "";
    let from = 0;
    const read = async () => {
      try {
        const part = await readSetupLog(id, from);
        if (!wanted) return;
        // A new attempt begins a new log.
        text = (part.size < from ? "" : text) + part.text;
        from = part.next;
        const more = part.next < part.size;
        const { failure, unmade } = part;
        if (!more) setOutput({ text, failure, unmade, problem: undefined });
        if (more) return void read();
      } catch (error) {
        if (!wanted) return;
        setOutput((was) => ({ ...was, problem: explain(error) }));
      }
      if (state === "setup_running") timer = setTimeout(read, AGAIN_MS);
    };
    void read();
    return () => {
      wanted = false;
      clearTimeout(timer);
    };
  }, [workspace, connected]);
  return output;
}

/** Follows the end while the user is there, and stays where they scroll to. */
export function LogView({
  output,
  running,
  label = "Setup log",
}: {
  output: SetupOutput;
  running: boolean;
  label?: string;
}) {
  const box = useRef<HTMLElement>(null);
  const follows = useRef(true);
  const [whole, setWhole] = useState(false);
  const text = plainLog(output.text ?? "");
  const { shown, before } = whole
    ? { shown: text, before: 0 }
    : endOf(text, LINES);
  // biome-ignore lint/correctness/useExhaustiveDependencies: after each new text.
  useLayoutEffect(() => {
    const at = box.current;
    if (at && follows.current) at.scrollTop = at.scrollHeight;
  }, [shown]);
  if (output.problem !== undefined) return <Problem>{output.problem}</Problem>;
  return (
    <div className="code-field">
      {before > 0 && (
        <div className="buttons">
          <span className="note">
            {counted(before, "line", "lines")} before this
          </span>
          <Button
            weight="quiet"
            onClick={() => {
              setWhole(true);
              box.current?.focus();
            }}
          >
            Show all
          </Button>
        </div>
      )}
      <section
        ref={box}
        className="log-view"
        // It scrolls, so it has to be reachable without a mouse.
        // biome-ignore lint/a11y/noNoninteractiveTabindex: for the keys that scroll.
        tabIndex={0}
        aria-label={label}
        onScroll={({ currentTarget: at }) => {
          follows.current =
            at.scrollHeight - at.scrollTop - at.clientHeight < 8;
        }}
      >
        <pre className="command" dir="ltr">
          {output.text === undefined
            ? "Asking for the log."
            : shown !== ""
              ? shown
              : running
                ? "Nothing printed yet."
                : "Nothing was printed."}
        </pre>
      </section>
    </div>
  );
}
