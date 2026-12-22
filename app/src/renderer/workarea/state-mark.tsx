import type { WaitingMark } from "@goober/protocol";
import type { TabFacts } from "./kinds/kinds.ts";

/**
 * - `waits`: amber. Something waits for the user.
 * - `unsure`: a gray ring. Nobody can tell whether something waits.
 * - `works`: a dot. It is at work.
 */
export type State = "waits" | "unsure" | "works";

/**
 * What goes on, beside an icon or a name and never in place of it. Whoever draws
 * it says the same in words, for a screen reader at least.
 */
export const Mark = ({ state }: { state: State }) => (
  <span
    className="tab-mark"
    data-state={state}
    data-waiting={state === "waits" ? "" : undefined}
    aria-hidden="true"
  />
);

/**
 * What goes on in a tab. It comes from the engine alone. A screen reader hears it
 * in the name of the tab.
 */
export function StateMark({
  mark,
  works = false,
}: {
  mark: WaitingMark | undefined;
  works?: TabFacts["works"];
}) {
  if (mark !== undefined)
    return <Mark state={"waiting" in mark ? "waits" : "unsure"} />;
  return works ? <Mark state="works" /> : null;
}
