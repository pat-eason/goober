// What somebody who reads a change does with it, above its text: see all of the
// file, go from one change to the next, and say that this one is viewed.

import type { ChangedFile } from "@goober/protocol";
import {
  type ChangesSeen,
  canBeViewed,
  nextToView,
  summaryOf,
} from "../drawer/data/changes.ts";
import { TickIcon } from "../drawer/tick-icon.tsx";
import { useTicks } from "../drawer/ticks.ts";
import { Button } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import { VIEWED } from "./words.ts";

/** Whether a key is one for the text, and not one of the Mac or the app. */
export const isPlain = (event: {
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
}): boolean => !event.metaKey && !event.ctrlKey && !event.altKey;

export interface Review {
  isViewed: boolean;
  /** The next one that wasn't viewed. */
  next: string | undefined;
  /** Every other one was viewed as well. */
  isLast: boolean;
  press: () => void;
}

/** Undefined for a file that can't be viewed, and while nobody knows of the marks. */
export function useReview(
  { list, marks }: ChangesSeen,
  file: ChangedFile | undefined,
  setViewed: (file: ChangedFile, viewed: boolean) => Promise<void>,
  open: ((path: string) => void) | undefined,
): Review | undefined {
  const { markOf, tick } = useTicks(marks, setViewed);
  if (file === undefined || marks === undefined || !canBeViewed(file))
    return undefined;
  const next = open && nextToView(summaryOf(list).files, marks, file.path);
  return {
    isViewed: markOf(file.path) === "viewed",
    next,
    isLast: next === undefined,
    press() {
      void tick(file).then((isViewed) => {
        if (isViewed && next !== undefined) open?.(next);
      });
    },
  };
}

export function ViewedButton({ isViewed, next, press }: Review) {
  const label = isViewed
    ? VIEWED.done
    : next === undefined
      ? VIEWED.last
      : VIEWED.next;
  return (
    <Button
      weight={isViewed ? "quiet" : "second"}
      title={isViewed ? VIEWED.back : undefined}
      aria-keyshortcuts="V"
      onClick={press}
    >
      {isViewed && <TickIcon />}
      {label}
      {!isViewed && (
        <span className="view-key" aria-hidden="true">
          V
        </span>
      )}
    </Button>
  );
}

/** To the change above or below. */
export function StepButtons({ step }: { step: (by: 1 | -1) => void }) {
  return (
    <>
      <Button
        weight="quiet"
        aria-label="Previous change"
        title="Previous change (P)"
        aria-keyshortcuts="P"
        onClick={() => step(-1)}
      >
        <Icon>
          <path d="M8 13V3.500M4 7.500l4-4 4 4" />
        </Icon>
      </Button>
      <Button
        weight="quiet"
        aria-label="Next change"
        title="Next change (N)"
        aria-keyshortcuts="N"
        onClick={() => step(1)}
      >
        <Icon>
          <path d="M8 3v9.500M4 8.500l4 4 4-4" />
        </Icon>
      </Button>
    </>
  );
}
