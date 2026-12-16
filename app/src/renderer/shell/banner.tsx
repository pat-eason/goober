import type { Cause, EngineStatus } from "../../preload/api.ts";
import { useEngineStatus } from "./engine.ts";
import { ConnectingIcon, StoppedIcon } from "./icons.tsx";

/** What went wrong, and what happens next. */
const TROUBLE: Record<Cause, string> = {
  lost: "The connection to Goober's engine was lost. Connecting again.",
  no_engine: "Goober's engine isn't running. Starting it and connecting again.",
  start_failed: "Goober's engine stopped while it was starting. Trying again.",
  inside_terminal:
    "Goober can't be opened from inside one of its own terminals. Open it from Finder or a terminal outside Goober.",
  other_version:
    "An engine of another Goober version is still running, and this app can't talk to it. Goober connects once that engine has stopped.",
  closed: "Goober closed the connection. Trying again.",
};

const text = (status: EngineStatus): string | undefined => {
  if (status.state === "connecting") return "Connecting to Goober's engine.";
  if (status.state === "reconnecting") return TROUBLE[status.cause];
  return undefined;
};

/**
 * Tells about the connection while there is none. The element is always there,
 * because a screen reader only follows one that it knew before the text came.
 */
export function Banner() {
  const status = useEngineStatus();
  const message = text(status);
  return (
    <div className="banner-place" role="status">
      {message !== undefined && (
        <p className="banner" data-state={status.state}>
          {status.state === "connecting" ? <ConnectingIcon /> : <StoppedIcon />}
          {message}
        </p>
      )}
    </div>
  );
}
