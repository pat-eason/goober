// To the page of whoever makes the tool that answers for a plan. It is a website,
// so it opens in the user's browser, and it says so to somebody who can't see that.

import { ButtonLink, type Weight } from "../settings/parts/parts.tsx";
import { MAKERS, nameOf, PLAN_TOOLS } from "../tools/names.ts";
import { WAY_WORDS } from "./place-words.ts";
import type { MakerWay } from "./places.ts";

/** One page says how to install the tool, and how to update it. */
const MAKER = MAKERS[PLAN_TOOLS.claude_plan];

export function MakerLink({ way, weight }: { way: MakerWay; weight: Weight }) {
  return (
    <ButtonLink
      weight={weight}
      href={MAKER}
      title={MAKER}
      aria-label={`${WAY_WORDS[way]}: ${nameOf(PLAN_TOOLS.claude_plan)}, on ${new URL(MAKER).host}`}
    >
      {WAY_WORDS[way]}
    </ButtonLink>
  );
}
