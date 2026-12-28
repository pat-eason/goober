// The other way to begin, for somebody who works with a coding tool: a project,
// and that opens in it. It needs no agent, no key and no limits. Which of them
// this Mac has is looked for on the page it leads to, because that starts the
// user's shell, and they have only just opened the app.

import { useId } from "react";
import { placeOf } from "../nav/places.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import { RUNNABLE, TOOL_NAMES } from "../tools/names.ts";
import "./with-tool.css";

const NAMES = new Intl.ListFormat("en", { type: "disjunction" }).format(
  RUNNABLE.map((tool) => TOOL_NAMES[tool]),
);

export function WithTool() {
  const heading = useId();
  return (
    <section className="home-card with-tool" aria-labelledby={heading}>
      <div className="with-tool-about">
        <h2 id={heading}>Work with {NAMES}</h2>
        <p className="note">
          It opens in a terminal, on a branch of its own. It needs none of the
          steps above.
        </p>
      </div>
      <ButtonLink weight="main" href={placeOf.newProjectWithTool}>
        Choose a repository
      </ButtonLink>
    </section>
  );
}
