// What would be sent, as the engine puts it together. A preview is good for one
// send and only while nothing about it changes, so it is asked for again whenever
// something has. Only the last answer counts, and only what is shown can be sent.

import type {
  CodingRun,
  ReviewPreview,
  ReviewTarget,
  ReviewWhat,
} from "@goober/protocol";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type AgentEntry, listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import type { What } from "./asking.ts";

export interface Previewed {
  /** What was asked for has been answered, so this is what goes. */
  shown: ReviewPreview | undefined;
  /** The last one, while the next one is on its way. */
  last: ReviewPreview | undefined;
  /** The text of the user's that this one was asked for with. */
  lastNote: string | undefined;
  /**
   * What the user can take to the tool themselves. It is the last one, unless the
   * text or who gets it is another one now. What the run does changes nothing.
   */
  toCopy: ReviewPreview | undefined;
  /** The run is in another conversation than when the user first saw this. */
  isElsewhere: boolean;
  problem: unknown;
  again: () => void;
}

/** While somebody types, the engine isn't asked for each letter. */
const TYPED_MS = 250;

const wireOf = (what: What, leftOut: ReadonlySet<string>): ReviewWhat =>
  what.kind === "note"
    ? { kind: "note", text: what.text }
    : { kind: "comments", ids: what.ids.filter((id) => !leftOut.has(id)) };

/**
 * Without anybody who gets it nothing is asked for. `run` or `agent` is the one that
 * is to get it. What a run does decides what a send does, and the model of an agent
 * who else reads it.
 */
export function usePreview(
  folder: string,
  what: What,
  leftOut: ReadonlySet<string>,
  to: ReviewTarget | undefined,
  run: CodingRun | undefined,
  agent?: AgentEntry,
): Previewed {
  const [times, setTimes] = useState(0);
  const [answer, setAnswer] = useState<{
    for: string;
    preview?: ReviewPreview;
    problem?: unknown;
  }>();
  const last = useRef<{
    for: string;
    preview: ReviewPreview;
    note: string | undefined;
    isElsewhere: boolean;
  }>(undefined);
  /** The conversation of each run when it was first shown. */
  const first = useRef(new Map<string | null, string>());
  const wanted = useMemo(
    () =>
      JSON.stringify({
        params: { workspace_id: folder, what: wireOf(what, leftOut), to },
        times,
      }),
    [folder, what, leftOut, to, times],
  );
  const { state, live } = run ?? {};
  const now = [state, live?.reason, live?.running];
  const asked = `${wanted} ${JSON.stringify([...now, agent?.provider, agent?.model])}`;
  const isNote = what.kind === "note";
  useEffect(() => {
    let isOld = false;
    const { params } = JSON.parse(wanted);
    if (params.to === undefined) return;
    const ask = () =>
      call("review.preview", params).then(
        ({ value }) => {
          if (isOld) return;
          const note = params.what.text;
          const { run_id, conversation: now } = value;
          const before = first.current.get(run_id) ?? now;
          // A tool that has only just begun doesn't have one yet.
          if (before !== null) first.current.set(run_id, before);
          const isElsewhere = now !== null && now !== before;
          last.current = { for: wanted, preview: value, note, isElsewhere };
          setAnswer({ for: asked, preview: value });
        },
        (problem) => {
          if (!isOld) setAnswer({ for: asked, problem });
        },
      );
    const wait = isNote && last.current !== undefined ? TYPED_MS : 0;
    const timer = setTimeout(ask, wait);
    return () => {
      isOld = true;
      clearTimeout(timer);
    };
  }, [asked, wanted, isNote]);

  const answered = answer?.for === asked ? answer : undefined;
  const shown = answered?.preview;
  const again = useCallback(() => setTimes((times) => times + 1), []);
  // Another conversation alone changes nothing that a run says about itself.
  const id = run?.id;
  useEffect(
    () =>
      listen((message) => {
        if (message.push !== "event" || message.entity_id !== id) return;
        if (message.kind === "coding_run.session") again();
      }),
    [id, again],
  );
  // It ends by itself after a while.
  const ends = shown?.expires_in_ms;
  useEffect(() => {
    if (ends === undefined) return;
    const timer = setTimeout(again, ends);
    return () => clearTimeout(timer);
  }, [ends, again]);
  return {
    shown,
    last: last.current?.preview,
    lastNote: last.current?.note,
    toCopy: last.current?.for === wanted ? last.current.preview : undefined,
    isElsewhere: last.current?.isElsewhere ?? false,
    problem: answered?.problem,
    again,
  };
}
