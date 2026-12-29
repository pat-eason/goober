// The one example that the whole page tells. Everything that a picture or a sentence
// names is from here, so they can't tell two different stories. None of it is real.
//
// The sum is right: three at 5.49 with 15% off are 13.9995, so 14.00. Rounded one by
// one they are 4.67 each, so 14.01.

import type { Color, Icon } from "@goober/protocol";
import { RUNNABLE, TOOL_NAMES } from "../tools/names.ts";

interface Marked {
  name: string;
  color: Color;
  icon: Icon;
}

export interface Somebody {
  name: string;
  /** Which color it has. */
  place: number;
}

export const CHANNEL: Marked = { name: "Billing", color: "rose", icon: "card" };

export const PROJECT: Marked = {
  name: "Fix incorrect cart totals",
  color: "periwinkle",
  icon: "cart",
};

/** Another one in the same channel. */
export const OTHER: Marked = {
  name: "Refund fees",
  color: "sand",
  icon: "tag",
};

export const SESSIONS = [
  "Reproduce the discrepancy",
  "Choose a rounding rule",
] as const;

export const PLANNER: Somebody = { name: "Planner", place: 0 };
export const FINCH: Somebody = { name: "Finch", place: 1 };

/** The coding tools that Goober can start. */
export const [TOOL, OTHER_TOOL] = RUNNABLE.map((tool) => TOOL_NAMES[tool]) as [
  string,
  string,
];

export const REPOSITORY = "shop";
export const BASE = "main";
export const BRANCH = "goober/fix-incorrect-cart-totals";
export const OWN_FOLDER = "~/code/shop";
/** Without the folder that all of them are in, which only the engine names. */
export const FOLDER = "…/shop/fix-incorrect-cart-totals";

export const FILE = "totals.ts";
export const OTHER_FILE = "cart.ts";
export const COMMAND = "pnpm test totals";
export const TEST = "expect(total(cart)).toBe(14.00)";

/** Instructions that somebody wrote for a coding tool, in the repository. */
export const SKILL = "money-rules";

export const TASK = "Round once for each order";
export const DONE_WHEN = "3 at 5.49 with 15% off cost 14.00";

/** What is in the file before and after. */
export const [BEFORE, AFTER] = [
  "sum(lines.map(round))",
  "round(sum(lines))",
] as const;
