import { useCallback, useEffect, useState } from "react";
import { useEngineStatus } from "../../shell/engine.ts";
import { explain } from "./problems.ts";

export type Answer<T> =
  | { state: "asking" }
  | { state: "answered"; value: T }
  | { state: "failed"; problem: string };

/**
 * The answer to a question that only one screen has, and that no event tells
 * about. It is asked when the screen opens, when the question is another one,
 * and when a connection that was lost is back. `again` asks once more, and
 * until that is answered the old answer stays.
 *
 * `ask` has to come from `useCallback`, or every drawing is another question.
 */
export function useAnswer<T>(ask: () => Promise<T>) {
  const [known, setKnown] = useState<{ to: unknown; answer: Answer<T> }>();
  const [round, setRound] = useState(0);
  const connected = useEngineStatus().state === "connected";
  // biome-ignore lint/correctness/useExhaustiveDependencies: another round asks again.
  useEffect(() => {
    if (!connected) return;
    let wanted = true;
    const take = (answer: Answer<T>) => {
      if (wanted) setKnown({ to: ask, answer });
    };
    ask().then(
      (value) => take({ state: "answered", value }),
      (error) => take({ state: "failed", problem: explain(error) }),
    );
    return () => {
      wanted = false;
    };
  }, [ask, connected, round]);
  const answer: Answer<T> =
    known?.to === ask ? known.answer : { state: "asking" };
  const again = useCallback(() => setRound((round) => round + 1), []);
  return { answer, again };
}
