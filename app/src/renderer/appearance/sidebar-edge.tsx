// The edge of the sidebar. The user drags it for longer names or for more room
// beside it, and it stays as it was left.

import { SETTINGS } from "@goober/protocol";
import { useRef, useState, useSyncExternalStore } from "react";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Edge } from "../shell/edge.tsx";
import { applySidebarWidth, MOST_SIDEBAR } from "../shell/layout/layout.ts";
import { choose } from "./change.ts";
import { STANDARD, useLook } from "./look.tsx";

const KEY = "look.sidebar_width";
const { min: LEAST, max: MOST } = SETTINGS[KEY];

const watchWindow = (changed: () => void) => {
  window.addEventListener("resize", changed);
  return () => window.removeEventListener("resize", changed);
};
const mostHere = () =>
  Math.max(LEAST, Math.min(MOST, Math.floor(innerWidth * MOST_SIDEBAR)));

export function SidebarEdge() {
  const { [KEY]: stored, "look.session_side": side } = useLook();
  const most = useSyncExternalStore(watchWindow, mostHere, () => MOST);
  const within = (width: number) =>
    Math.round(Math.max(LEAST, Math.min(most, width)));
  const [now, setNow] = useState<number>();
  // The last step can come before the page is drawn with the one before it.
  const last = useRef<number>(undefined);
  const show = (width: number | undefined) => {
    last.current = width;
    setNow(width);
    applySidebarWidth(width ?? stored);
  };
  const keep = () => {
    const { current } = last;
    if (current === undefined) return;
    choose(KEY, current).then(
      () => {
        // Unless the user has gone on.
        if (last.current !== current) return;
        last.current = undefined;
        setNow(undefined);
      },
      (error) => {
        show(undefined);
        toast({ text: explain(error) });
      },
    );
  };
  return (
    <Edge
      label="Width of the sidebar"
      side={side}
      width={now ?? within(stored)}
      least={LEAST}
      most={most}
      move={(width) => show(within(width))}
      keep={keep}
      cancel={() => show(undefined)}
      reset={() => {
        show(within(STANDARD[KEY]));
        keep();
      }}
    />
  );
}
