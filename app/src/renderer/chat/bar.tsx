// A line above the field, or a button beside its own. It can go away under somebody
// who has pressed a button in it, and then the keyboard is where they write next.

import {
  type ComponentProps,
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
} from "react";

/** Gives the keyboard to the field below. It has to stay the same function. */
export const ToField = createContext<() => void>(() => {});

export function Bar({
  kind,
  close,
  isInRow = false,
  ...rest
}: Omit<ComponentProps<"div">, "className" | "onKeyDown" | "ref"> & {
  kind: string;
  /** Beside the button of the field, and not above the field. */
  isInRow?: boolean;
  /** For one that only has to be read. Escape does the same as its button. */
  close?: () => void;
}) {
  const toField = useContext(ToField);
  const bar = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const line = bar.current;
    return () => {
      // It is still in the page now, and it isn't any more after this.
      if (line?.contains(document.activeElement))
        queueMicrotask(() => {
          if (document.activeElement === document.body) toField();
        });
    };
  }, [toField]);
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: a key for what is in it.
    <div
      {...rest}
      className={isInRow ? "bar-in-row" : "bar"}
      data-bar={kind}
      ref={bar}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        close?.();
        toField();
      }}
    />
  );
}
