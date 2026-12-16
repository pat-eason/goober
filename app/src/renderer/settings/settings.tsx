// The frame of the settings. What is in them comes from registry.ts.

import { useEffect } from "react";
import { SettingsIcon } from "../nav/icons.tsx";
import { Ready } from "../nav/ready.tsx";
import { addressOf, useRoute } from "../shell/routes.ts";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { focusAfterOpening } from "./parts/messages.ts";
import { Page } from "./parts/parts.tsx";
import { SECTIONS } from "./registry.ts";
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

function Settings({ rest }: { rest: readonly string[] }) {
  const { id, title, lead, Component } = sectionAt(rest[0]);
  const wanted = rest[1];
  return (
    <>
      <Slot name="crumbs">Settings</Slot>
      {/* In a window without room for a sidebar. */}
      <div className="settings-nav-place">
        <SettingsNav />
      </div>
      <Page key={id} title={title} lead={lead}>
        <Ready>
          <Component rest={rest.slice(1)} />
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
    const inside = "input, select, textarea, button";
    focusAfterOpening(
      control?.matches(inside)
        ? control
        : control?.querySelector<HTMLElement>(inside),
    );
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
