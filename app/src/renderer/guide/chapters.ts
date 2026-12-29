// Which ideas are told together, in which order, and with which picture.

import type { ComponentType } from "react";
import type { IdeaId } from "./ideas.ts";
import { NEEDS_YOU } from "./pictures/needs-you.tsx";
import { OWN_CHECKOUT } from "./pictures/own-checkout.tsx";
import type { Drawing } from "./pictures/picture.tsx";
import { SHARED_BRANCH } from "./pictures/shared-branch.tsx";
import { SIDE_QUESTION } from "./pictures/side-question.tsx";
import {
  AtAndSlash,
  PlanKept,
  ToolAtWork,
  TwoAgents,
} from "./pictures/stills.tsx";
import { WAY } from "./pictures/way.tsx";

export type Chapter = {
  ideas: readonly [IdeaId, ...IdeaId[]];
} & (
  | { picture: Drawing }
  /** The example as the app shows it. It never moves. */
  | { still: ComponentType }
);

/** The first one is the whole way, and has all of the width. */
export const CHAPTERS: readonly [Chapter, ...Chapter[]] = [
  { ideas: ["change"], picture: WAY },
  { ideas: ["channel", "project", "session"], picture: SHARED_BRANCH },
  { ideas: ["checkout"], picture: OWN_CHECKOUT },
  { ideas: ["agents"], still: TwoAgents },
  { ideas: ["coding-tools"], still: ToolAtWork },
  { ideas: ["plan"], still: PlanKept },
  { ideas: ["threads"], picture: SIDE_QUESTION },
  { ideas: ["waiting"], picture: NEEDS_YOU },
  { ideas: ["at-and-slash"], still: AtAndSlash },
];
