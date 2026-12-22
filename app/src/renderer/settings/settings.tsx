// The frame of the settings. What is in them comes from registry.ts.

import { type ReactNode, useEffect } from "react";
import { SettingsIcon } from "../nav/icons.tsx";
import { PROJECTS } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { BackLink, useWayBack } from "../nav/way-back.tsx";
import { addressOf, go, parseRoute, useRoute } from "../shell/routes.ts";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { focusAfterOpening } from "./parts/messages.ts";
import { Page } from "./parts/parts.tsx";
import { SECTIONS } from "./registry.ts";
import type { Section } from "./section.ts";
import "./settings.css";

const sectionAt = (id: string | undefined) =>
  SECTIONS.find((section) => section.id === id) ?? SECTIONS[0];

/** The list of sections. It takes the place of the channels beside it. */
export function SettingsNav() {
  const { rest } = useRoute();
  const here = sectionAt(rest[0]);
  return (
    <nav className="settings-nav" aria-label="Sections of the settings">
      <p className="settings-title">Settings</p>
      {SECTIONS.map(({ id, label, apart, Hint }) => (
        <a
          key={id}
          className="nav-item"
          href={addressOf("settings", id)}
          aria-current={id === here.id ? "page" : undefined}
          data-apart={apart}
        >
          {label}
          {Hint && (
            <span className="nav-hint">
              <Hint />
            </span>
          )}
        </a>
      ))}
    </nav>
  );
}

/**
 * The conversation that this window was in right before the settings, as in an
 * address. Empty when it was anywhere else.
 */
let conversation: readonly string[] = [];

function noteConversation(): void {
  const { screen, rest } = parseRoute(location.hash);
  if (screen === "settings") return;
  const [kind, id, part] = rest;
  const isOne = screen === PROJECTS && kind === "session" && id !== undefined;
  // What can be set for a session is no conversation, and it is one step before.
  const until = part === "settings" ? 2 : undefined;
  conversation = isOne ? [screen, ...rest.slice(0, until)] : [];
}

/**
 * "Settings…" in the menu of the app, or Command and comma. Whoever is in the
 * settings already stays at their place. Called once, when the page begins.
 */
export function listenForSettings(): void {
  noteConversation();
  window.addEventListener("hashchange", noteConversation);
  window.goober.onMenu((choice) => {
    if (
      choice === "settings" &&
      parseRoute(location.hash).screen !== "settings"
    )
      go("settings");
  });
}

/** The page of a section that the address leads to, if it is one. */
const pageAt = ({ pages }: Section, id: string | undefined) =>
  pages?.find((page) => id === page.id || id?.startsWith(`${page.id}.`));

function Settings({ rest }: { rest: readonly string[] }) {
  const section = sectionAt(rest[0]);
  const wanted = rest[1];
  const page = pageAt(section, wanted);
  if (page)
    return (
      <Frame
        key={page.id}
        title={page.title}
        lead={page.lead}
        wanted={wanted}
        from={rest.slice(2)}
      >
        <page.Component />
      </Frame>
    );
  const { id, title, lead, Component } = section;
  return (
    <Frame
      key={id}
      title={title}
      lead={lead}
      wanted={wanted}
      from={rest.slice(2)}
    >
      <Component rest={rest.slice(1)} />
    </Frame>
  );
}

function Frame({
  title,
  lead,
  wanted,
  from,
  children,
}: {
  title: string;
  lead: string;
  wanted: string | undefined;
  /** Where somebody was sent from. */
  from: readonly string[];
  children: ReactNode;
}) {
  const way = useWayBack(from.length > 0 ? from : conversation);
  return (
    <>
      <Slot name="crumbs">Settings</Slot>
      {/* In a window without room for a sidebar. */}
      <div className="settings-nav-place">
        <SettingsNav />
      </div>
      <Page title={title} lead={lead} before={<BackLink way={way} />}>
        <Ready>
          {children}
          <Opened setting={wanted} />
        </Ready>
      </Page>
    </>
  );
}

/** Takes the keyboard to the setting that the address names, if it does. */
function Opened({ setting }: { setting: string | undefined }) {
  useEffect(() => {
    if (setting === undefined) return;
    const control = document.querySelector<HTMLElement>(
      `[data-setting-id="${CSS.escape(setting)}"]`,
    );
    if (control === null) return;
    const inside = "input, select, textarea, button";
    const target = () =>
      control.matches(inside)
        ? control
        : // Of radio buttons the one that is chosen, which is where Tab stops.
          (control.querySelector<HTMLElement>("input[type=radio]:checked") ??
          control.querySelector<HTMLElement>(inside));
    if (target()) {
      focusAfterOpening(target());
      return;
    }
    // The buttons of a key come with an answer of the engine. Whoever has gone
    // on to something else by then stays there.
    const observer = new MutationObserver(() => {
      if (!target()) return;
      observer.disconnect();
      if (document.activeElement?.matches("body, main, main h1"))
        target()?.focus();
    });
    observer.observe(control, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [setting]);
  return null;
}

export const settings: Screen = {
  id: "settings",
  label: "Settings",
  icon: <SettingsIcon />,
  place: "end",
  Component: Settings,
};
