import type { ComponentType, ReactNode } from "react";

/** A part of the app that has an icon in the strip. */
export interface Screen {
  /** In its address, so it stays the same from version to version. */
  id: string;
  label: string;
  icon: ReactNode;
  /** At which end of the strip its icon is. */
  place: "start" | "end";
  /** `rest` is what follows the id in the address. */
  Component: ComponentType<{ rest: readonly string[] }>;
}
