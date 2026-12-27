import { setSetting, useSetting } from "../nav/data/workspace.ts";
import { Toggle } from "./parts/saved.tsx";
import type { Section } from "./section.ts";

const NOTIFICATIONS = [
  {
    id: "notify.need",
    label: "A session needs you",
    note: "Says which session and project, never what it asked.",
    synonyms: ["alert", "waiting", "question", "blocked"],
  },
  {
    id: "notify.done",
    label: "A coding agent finishes",
    note: "Says which one, and in which project.",
    synonyms: ["alert", "done", "ready", "complete"],
  },
  {
    id: "notify.limit",
    label: "A spending limit is reached",
    note: "Chat agents pause until you answer.",
    // Whoever types only the money wants the limits themselves.
    synonyms: ["alert", "money alert", "budget alert", "cost alert"],
  },
  {
    id: "notify.sound",
    label: "Play a sound",
    note: "With every notification above.",
    synonyms: ["mute", "quiet", "noise", "audio"],
  },
] as const;

function Notifications() {
  return (
    <div className="rows">
      {NOTIFICATIONS.map(({ id, label, note }) => (
        <Notification key={id} id={id} label={label} note={note} />
      ))}
    </div>
  );
}

function Notification({
  id,
  label,
  note,
}: {
  id: (typeof NOTIFICATIONS)[number]["id"];
  label: string;
  note: string;
}) {
  const on = useSetting(id);
  return (
    <Toggle
      data-setting-id={id}
      name={label}
      note={note}
      on={on === true}
      save={(on) => setSetting(id, on)}
    />
  );
}

export const notifications: Section = {
  id: "notifications",
  label: "Notifications",
  title: "Notifications",
  lead: "They come while you are in another app. With Goober in front, the top of its window says the same.",
  controls: NOTIFICATIONS.map(({ id, label, note, synonyms }) => ({
    id,
    label,
    synonyms,
    // Without one of the others somebody can miss that they are waited for.
    ...(id === "notify.sound" && {
      itself: <Notification id={id} label={label} note={note} />,
    }),
    kind: "switch",
    apply: (on) => setSetting(id, on),
  })),
  Component: Notifications,
};
