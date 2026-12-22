// Places in the window's frame that the screen on display fills.

import { createContext, type ReactNode, useContext } from "react";
import { createPortal } from "react-dom";

/**
 * - `crumbs`: where the user is, after the logo.
 * - `actions`: the end of the top bar.
 * - `meters`: the end of the status bar.
 */
export type SlotName = "crumbs" | "actions" | "meters";

export type Slots = Readonly<Record<SlotName, HTMLElement | null>>;

const NOWHERE: Slots = { crumbs: null, actions: null, meters: null };

export const SlotContext = createContext<Slots>(NOWHERE);

/**
 * Where several things are on display side by side, one at a time has the frame.
 * What is in a closed one fills nothing there.
 */
export function SlotGate({
  open,
  children,
}: {
  open: boolean;
  children: ReactNode;
}) {
  const slots = useContext(SlotContext);
  return <SlotContext value={open ? slots : NOWHERE}>{children}</SlotContext>;
}

/** Shows its children in the frame for as long as the screen is there. */
export function Slot({
  name,
  children,
}: {
  name: SlotName;
  children: ReactNode;
}) {
  const place = useContext(SlotContext)[name];
  return place === null ? null : createPortal(children, place);
}
