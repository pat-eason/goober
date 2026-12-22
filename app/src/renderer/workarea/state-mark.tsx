import type { WaitingMark } from "@goober/protocol";
import type { TabFacts } from "./kinds/kinds.ts";

/**
 * What goes on in a tab, beside its icon and never in place of it. It comes from
 * the engine alone. A screen reader hears it in the name of the tab.
 *
 * - Amber, and it pulses: something waits for the user.
 * - A gray ring: nobody can tell whether something waits.
 * - A dot: it is at work.
 */
export function StateMark({
  mark,
  works = false,
}: {
  mark: WaitingMark | undefined;
  works?: TabFacts["works"];
}) {
  if (mark !== undefined && "waiting" in mark)
    return (
      <span
        className="tab-mark"
        data-state="waits"
        data-waiting=""
        aria-hidden="true"
      />
    );
  if (mark === undefined && !works) return null;
  return (
    <span
      className="tab-mark"
      data-state={mark === undefined ? "works" : "unsure"}
      aria-hidden="true"
    />
  );
}
