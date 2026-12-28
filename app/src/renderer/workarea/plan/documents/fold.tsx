// Something of a document that is only there for who looks for it, or that can be
// put away. Its heading is the button.

import { type ReactNode, useId } from "react";
import { DownIcon } from "../../../shell/icons.tsx";

export function Fold({
  title,
  count,
  isOpened,
  toggle,
  children,
}: {
  title: ReactNode;
  count?: number;
  isOpened: boolean;
  toggle: () => void;
  children: ReactNode;
}) {
  const inside = useId();
  return (
    <>
      <button
        type="button"
        className="task-open tasks-fold"
        aria-expanded={isOpened}
        aria-controls={isOpened ? inside : undefined}
        onClick={toggle}
      >
        <DownIcon />
        {title}
        {count !== undefined && (
          <>
            {" "}
            <span className="plan-count">{count.toLocaleString("en")}</span>
          </>
        )}
      </button>
      {isOpened && <div id={inside}>{children}</div>}
    </>
  );
}
