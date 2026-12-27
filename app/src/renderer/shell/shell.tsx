// The frame of the window: top bar, icon strip, sidebar, the screen on display
// and the status bar. How they are arranged is in layout/shell.css, and follows
// the attributes of the document that layout/layout.ts sets.

import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { Banner } from "./banner.tsx";
import { useEngineStatus } from "./engine.ts";
import { Logo } from "./icons.tsx";
import "./layout/shell.css";
import { addressOf, useRoute } from "./routes.ts";
import type { Screen } from "./screens.ts";
import { SlotContext } from "./slots.tsx";
import "./tokens/tokens.css";

export function Shell({
  screens,
  sidebar,
  sidebarEdge,
}: {
  /** In the order of their icons. The first one is where the app opens. */
  screens: readonly [Screen, ...Screen[]];
  sidebar: ReactNode;
  /** With what its width can be changed. */
  sidebarEdge: ReactNode;
}) {
  const route = useRoute();
  const screen = screens.find(({ id }) => id === route.screen) ?? screens[0];
  const [crumbs, setCrumbs] = useState<HTMLElement | null>(null);
  const [actions, setActions] = useState<HTMLElement | null>(null);
  const [drawer, setDrawer] = useState<HTMLElement | null>(null);
  const [meters, setMeters] = useState<HTMLElement | null>(null);
  const slots = useMemo(
    () => ({ crumbs, actions, drawer, meters }),
    [crumbs, actions, drawer, meters],
  );
  const main = useFocusOnChange(screen.id);
  return (
    <SlotContext value={slots}>
      <div className="shell">
        <header className="top-bar">
          <Logo />
          <div className="crumbs" ref={setCrumbs} />
          <div className="actions" ref={setActions} />
          <div className="drawer-buttons" ref={setDrawer} />
        </header>
        <Banner />
        <div className="body">
          <Strip screens={screens} shown={screen.id} />
          <div className="work">
            <nav className="sidebar" aria-label="Workspace">
              <div className="sidebar-inside panel">{sidebar}</div>
              {sidebarEdge}
            </nav>
            <div className="screen panel">
              {/* Not the panel itself. In a row whose order is the one that is
                  seen, Tab would skip all of an item that it cannot stop at. */}
              <main ref={main} tabIndex={-1}>
                <screen.Component key={screen.id} rest={route.rest} />
              </main>
            </div>
          </div>
        </div>
        <footer className="status-bar">
          <Connection />
          <div className="meters" ref={setMeters} />
        </footer>
      </div>
    </SlotContext>
  );
}

function Strip({
  screens,
  shown,
}: {
  screens: readonly Screen[];
  shown: string;
}) {
  return (
    <nav className="strip panel" aria-label="Goober">
      {(["start", "end"] as const).map((place) => (
        <div className="strip-group" key={place}>
          {screens
            .filter((screen) => screen.place === place)
            .map(({ id, label, icon }) => (
              <a
                key={id}
                className="strip-item"
                href={addressOf(id)}
                title={label}
                aria-current={id === shown ? "page" : undefined}
              >
                {icon}
                <span className="strip-name">{label}</span>
              </a>
            ))}
        </div>
      ))}
    </nav>
  );
}

const STATE = {
  connecting: "Connecting",
  connected: "Connected",
  reconnecting: "Not connected",
};

function Connection() {
  const { state } = useEngineStatus();
  return (
    <span className="connection" data-engine={state}>
      <span className="dot" aria-hidden="true" />
      {STATE[state]}
    </span>
  );
}

/**
 * Move the keyboard to a new screen when the user goes there, or it stays on
 * an icon and the next Tab leads away from what was just opened.
 */
function useFocusOnChange(id: string) {
  const ref = useRef<HTMLElement>(null);
  const before = useRef(id);
  useEffect(() => {
    if (before.current === id) return;
    before.current = id;
    // Its top edge is below the padding, and a page opens with that in view.
    ref.current?.focus({ preventScroll: true });
  }, [id]);
  return ref;
}
