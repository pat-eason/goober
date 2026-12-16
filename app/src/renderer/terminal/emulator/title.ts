import { HIDDEN_CLASS } from "../../shell/hidden.ts";

/** Enough for a tab and its tooltip. */
const LONGEST = 80;

/** Controls, line ends, and what is not seen or reorders what is around it. */
const NO_TEXT = new RegExp(
  `[\\p{Cc}\\p{Cn}\\p{Co}\\p{Cs}${HIDDEN_CLASS}]`,
  "gu",
);

/**
 * The title that a program gave itself. Whoever wrote the program's output
 * chose it, so it is only ever shown as that, and never as a name for anything.
 */
export function cleanTitle(title: string): string {
  // First cut, so that a megabyte of it is not looked through.
  const text = title
    .slice(0, 4 * LONGEST)
    .replace(NO_TEXT, " ")
    .replace(/\s+/g, " ")
    .trim();
  const characters = [...text];
  return characters.length > LONGEST
    ? `${characters.slice(0, LONGEST - 1).join("")}…`
    : text;
}
