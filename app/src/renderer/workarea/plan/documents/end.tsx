// Saying that something was read. The button is where the text ends, and it does
// nothing before that end has been on the screen: whoever hasn't got there can't have
// read it. The keyboard gets there by going to the button.

import type { PlanDocument } from "@goober/protocol";
import { type RefObject, useEffect, useRef, useState } from "react";
import { announce } from "../../../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../../../settings/parts/parts.tsx";
import { markRead, noteSeen } from "./data/changes.ts";
import { NEWS } from "./words.ts";

/** Any part of it is on the screen. That says nothing of whether somebody looks. */
function useOnScreen(
  what: RefObject<Element | null>,
  /** With another one it begins again. */
  of: string,
  isThere: () => void,
): void {
  const there = useRef(isThere);
  there.current = isThere;
  // biome-ignore lint/correctness/useExhaustiveDependencies: it is another text then.
  useEffect(() => {
    if (what.current === null) return;
    const watcher = new IntersectionObserver((all) => {
      if (all.some(({ isIntersecting }) => isIntersecting)) there.current();
    });
    watcher.observe(what.current);
    return () => watcher.disconnect();
  }, [what, of]);
}

/** For the lists, which say what has changed since somebody looked. */
export function useLooked(
  text: RefObject<Element | null>,
  document: PlanDocument | undefined,
): void {
  const { id = "", version = 0, seen = null } = document ?? {};
  useOnScreen(text, `${id}/${version}`, () => {
    if (id === "" || version <= (seen ?? 0)) return;
    // Whether it was noted makes no difference to what is on the page.
    noteSeen(id, version).catch(() => {});
  });
}

/** Below what is to be read. `version` is the one that is above it. */
export function ReadIt({ id, version }: { id: string; version: number }) {
  const end = useRef<HTMLButtonElement>(null);
  const [reached, setReached] = useState<number>();
  const { busy, problem, run } = useAction();
  useOnScreen(end, `${id}/${version}`, () => setReached(version));
  return (
    <div className="doc-end">
      <Button
        ref={end}
        // It can have the keyboard, and gets on the screen with that.
        busy={busy || reached !== version}
        onClick={() =>
          void run(async () => {
            await markRead(id, version);
            announce(NEWS.isRead);
          })
        }
      >
        {NEWS.read}
      </Button>
      <span className="doc-facts">{NEWS.why}</span>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
