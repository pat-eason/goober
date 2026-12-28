// The button that folds a channel or a project in the sidebar. It is in the place
// of the mark for as long as the pointer or the keyboard is on the row, so no row
// needs more room for it.

import { flushSync } from "react-dom";
import { DownIcon } from "../shell/icons.tsx";
import { fold } from "./data/folds.ts";

/** What can be folded or unfolded, and what else can be with it. */
export interface Foldable {
  id: string;
  isFolded: boolean;
  /** All of its kind. */
  all: readonly string[];
}

export const turn = ({ id, isFolded }: Foldable): void => fold([id], !isFolded);

/** All of them the way that this one goes. */
export const turnAll = ({ isFolded, all }: Foldable): void =>
  fold(all, !isFolded);

/** Right and Left, as in every tree on a Mac. */
export function turnByKey(it: Foldable, key: string): boolean {
  if (key !== (it.isFolded ? "ArrowRight" : "ArrowLeft")) return false;
  turn(it);
  return true;
}

/** Rows above it can go or come, and it stays under the pointer all the same. */
function inPlace(button: HTMLElement, change: () => void): void {
  const top = () => button.getBoundingClientRect().top;
  const before = top();
  flushSync(change);
  const list = button.closest(".tree-list");
  if (list) list.scrollTop += top() - before;
}

export function FoldButton({
  of: it,
  inside,
  name,
}: {
  of: Foldable;
  /** What is in it. */
  inside: "projects" | "sessions";
  name: string;
}) {
  return (
    <button
      type="button"
      className="tree-fold"
      aria-label={`${inside === "projects" ? "Projects" : "Sessions"} in ${name}`}
      aria-expanded={!it.isFolded}
      title={`${it.isFolded ? "Show" : "Hide"} its ${inside}. With Option, those of all ${inside === "projects" ? "channels" : "projects"}`}
      onClick={({ altKey, currentTarget }) =>
        inPlace(currentTarget, () => (altKey ? turnAll : turn)(it))
      }
    >
      <DownIcon />
    </button>
  );
}
