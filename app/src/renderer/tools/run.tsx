// What a screen with a coding run says about its tool. Whoever shows a run, or
// starts one, puts these there. They take the tool from the run.

import type { CodingRun } from "@goober/protocol";
import { placeOf } from "../nav/places.ts";
import { ASKS_FOR_TRUST, canPark } from "./names.ts";
import { noParkWords, runWords } from "./words.ts";
import "./tools.css";

/**
 * Why Goober can't tell more about a run, and nothing when it can. `from` is
 * the way back from the page that says how a tool is allowed to report.
 */
export function RunNote({
  run: { tool, live },
  from,
}: {
  run: Pick<CodingRun, "tool" | "live">;
  from?: readonly string[];
}) {
  const words = runWords(tool, live?.reason ?? null);
  if (words === undefined) return null;
  return (
    <p className="note" role="status">
      {words}
      {tool === ASKS_FOR_TRUST && live?.reason === "untracked" && (
        <>
          {" "}
          <a href={placeOf.toolReports(from)}>Turn on reporting</a>
        </>
      )}
    </p>
  );
}

/** In place of the button that parks a run, for a tool that has none. */
export const NoPark = ({ tool }: { tool: string }) =>
  canPark(tool) ? null : <p className="note">{noParkWords(tool)}</p>;
