// Where the user was last, as it was when the search opened. It is asked for
// once: a list that sorts itself again would move away from under the finger.

import type { RecentSession, Session } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { newestFirst } from "../nav/data/arrange.ts";
import { call, useEngineStatus } from "../shell/engine.ts";

/** Nobody notices an empty list for so long. */
const WAIT = 100;

export interface LastUsed {
  /** Undefined while it is asked for. */
  order: readonly string[] | undefined;
  /** What goes on in them, which can come later. */
  doing: ReadonlyMap<string, RecentSession>;
}

export function useLastUsed(sessions: ReadonlyMap<string, Session>): LastUsed {
  const connected = useEngineStatus().state === "connected";
  const [used, setUsed] = useState<LastUsed>({
    order: undefined,
    doing: new Map(),
  });
  const known = useRef(sessions);
  known.current = sessions;
  useEffect(() => {
    let wanted = true;
    // The newest are the best guess when the engine has no answer.
    const guess = () => {
      const order = newestFirst(known.current.values())
        .filter(({ state }) => state === "open")
        .map(({ id }) => id);
      setUsed((before) => (before.order ? before : { ...before, order }));
    };
    if (!connected) {
      guess();
      return;
    }
    const timer = setTimeout(guess, WAIT);
    call("session.recent", {}).then(
      ({ value }) => {
        if (!wanted) return;
        clearTimeout(timer);
        setUsed(({ order }) => ({
          order: order ?? value.map(({ id }) => id),
          doing: new Map(value.map((each) => [each.id, each])),
        }));
      },
      () => wanted && guess(),
    );
    return () => {
      wanted = false;
      clearTimeout(timer);
    };
  }, [connected]);
  return used;
}
