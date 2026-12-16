import type { ReactNode } from "react";
import { usePhase } from "./data/workspace.ts";

/**
 * Shows its children once the app knows what there is. After that they stay,
 * with what was known last, also while the connection is gone: the banner says
 * so, and a change that can't be made says so too.
 */
export function Ready({ children }: { children: ReactNode }) {
  const phase = usePhase();
  if (phase === "ready") return children;
  return (
    <p className="soft" role="status">
      {phase === "loading"
        ? "Getting everything from Goober's engine."
        : "Goober can't read what its engine has yet. It keeps trying."}
    </p>
  );
}
