// Where the text is taken from, when there is more than the conversation. The text
// below says itself what it is, so changing this alone changes nothing that is sent.

import type { Project, Session } from "@goober/protocol";
import { useId } from "react";
import type { Brief } from "./data/briefs.ts";
import { useBriefSources } from "./sources.ts";
import { FROM } from "./words.ts";

export function SourcePicker({
  session,
  project,
  brief,
  chosen,
  choose,
  take,
}: {
  session: Session;
  project: Project;
  brief: Brief | undefined;
  /** Undefined for the conversation. */
  chosen: string | undefined;
  choose: (source: string | undefined) => void;
  take: (brief: Brief) => void;
}) {
  const name = useId();
  const sources = useBriefSources();
  if (sources.length === 0) return null;
  // It can be one that this version of the app doesn't have.
  const now = sources.find(({ id }) => id === chosen);
  return (
    <div className="handoff-source">
      <fieldset className="plain">
        <legend className="label">{FROM.source}</legend>
        <div className="modes">
          <label>
            <input
              type="radio"
              name={name}
              checked={now === undefined}
              onChange={() => choose(undefined)}
            />
            {FROM.conversation}
          </label>
          {sources.map(({ id, label }) => (
            <label key={id}>
              <input
                type="radio"
                name={name}
                checked={id === now?.id}
                onChange={() => choose(id)}
              />
              {label}
            </label>
          ))}
        </div>
      </fieldset>
      {now && (
        <now.Panel
          session={session}
          project={project}
          brief={brief}
          take={take}
        />
      )}
    </div>
  );
}
