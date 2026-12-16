import { useEngineStatus } from "./engine.ts";
import { HomeIcon } from "./icons.tsx";
import type { Screen } from "./screens.ts";
import { Slot } from "./slots.tsx";

function Home() {
  const status = useEngineStatus();
  const connected = status.state === "connected";
  return (
    <>
      <Slot name="crumbs">Home</Slot>
      <h1>{connected ? "Goober is ready" : "Waiting for Goober's engine"}</h1>
      <p className="soft">
        {connected
          ? "Its engine runs in the background, and keeps running when you close this window or quit the app."
          : "This screen continues by itself as soon as the engine answers."}
      </p>
      {connected && (
        <p className="soft">
          Engine version <span className="code">{status.version}</span>
        </p>
      )}
    </>
  );
}

export const home: Screen = {
  id: "home",
  label: "Home",
  icon: <HomeIcon />,
  place: "start",
  Component: Home,
};
