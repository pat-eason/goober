// This file was generated from the Rust crate goober-engine. Do not edit it.
import type { SettingInfo } from "./settings.js";

/** Every setting there is. */
export const SETTINGS = {
  "look.palette": {
    group: "look",
    type: "name",
    names: [
      "charcoal",
      "midnight",
      "spruce",
      "plum",
      "paper",
      "high_contrast",
      "own",
    ],
    default: "charcoal",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.own_base": {
    group: "look",
    type: "color",
    default: "#1c1a22",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.own_track": {
    group: "look",
    type: "color",
    default: "#9ad0c2",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.font": {
    group: "look",
    type: "font",
    names: [
      "figtree",
      "inter",
      "ibm_plex_sans",
      "atkinson_hyperlegible",
      "system",
    ],
    default: "figtree",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.reading_font": {
    group: "look",
    type: "font",
    names: [
      "interface",
      "figtree",
      "inter",
      "ibm_plex_sans",
      "atkinson_hyperlegible",
      "system",
    ],
    default: "interface",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.mono": {
    group: "look",
    type: "font",
    names: ["jetbrains_mono", "fira_code", "ibm_plex_mono", "menlo"],
    default: "jetbrains_mono",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.size": {
    group: "look",
    type: "number",
    min: 11,
    max: 22,
    default: 14,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.reading_size": {
    group: "look",
    type: "number",
    min: 12,
    max: 28,
    default: 15,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.mono_size": {
    group: "look",
    type: "number",
    min: 10,
    max: 28,
    default: 13,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.reading_lines": {
    group: "look",
    type: "name",
    names: ["tight", "normal", "loose"],
    default: "normal",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.mono_lines": {
    group: "look",
    type: "name",
    names: ["tight", "normal", "loose"],
    default: "normal",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.space": {
    group: "look",
    type: "name",
    names: ["compact", "roomy"],
    default: "compact",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.strip": {
    group: "look",
    type: "name",
    names: ["left", "right", "top", "bottom"],
    default: "left",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.names": {
    group: "look",
    type: "name",
    names: ["icons", "icons_and_names"],
    default: "icons",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.session_side": {
    group: "look",
    type: "name",
    names: ["left", "right"],
    default: "left",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.sidebar_width": {
    group: "look",
    type: "number",
    min: 200,
    max: 480,
    default: 264,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.home_scene": {
    group: "look",
    type: "name",
    names: ["rotate", "valley", "coast", "lake", "none"],
    default: "rotate",
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.home_animate": {
    group: "look",
    type: "switch",
    default: true,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "look.waiting_still": {
    group: "look",
    type: "switch",
    default: false,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "notify.need": {
    group: "notify",
    type: "switch",
    default: true,
    tool_access: "card",
    user_only: false,
    undoable: true,
  },
  "notify.done": {
    group: "notify",
    type: "switch",
    default: true,
    tool_access: "card",
    user_only: false,
    undoable: true,
  },
  "notify.limit": {
    group: "notify",
    type: "switch",
    default: true,
    tool_access: "card",
    user_only: false,
    undoable: true,
  },
  "notify.sound": {
    group: "notify",
    type: "switch",
    default: false,
    tool_access: "right_away",
    user_only: false,
    undoable: true,
  },
  "tools.build_with": {
    group: "tools",
    type: "name",
    names: ["claude", "codex", "opencode", "pi"],
    default: "claude",
    tool_access: "card",
    user_only: false,
    undoable: true,
  },
  "tools.warn_above": {
    group: "tools",
    type: "number",
    min: 1,
    max: 99,
    default: 6,
    tool_access: "card",
    user_only: false,
    undoable: true,
  },
  "tools.claude.path": {
    group: "tools",
    type: "text",
    most: 1023,
    lines: false,
    empty: false,
    default: null,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "tools.codex.path": {
    group: "tools",
    type: "text",
    most: 1023,
    lines: false,
    empty: false,
    default: null,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "tools.editor": {
    group: "tools",
    type: "name",
    names: [
      "first",
      "vscode",
      "cursor",
      "zed",
      "windsurf",
      "vscode_insiders",
      "vscodium",
      "sublime",
      "intellij",
      "webstorm",
      "pycharm",
      "goland",
      "rustrover",
      "rubymine",
      "phpstorm",
      "nova",
      "bbedit",
      "textmate",
      "xcode",
    ],
    default: "first",
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "assistant.name": {
    group: "assistant",
    type: "text",
    most: 100,
    lines: false,
    empty: false,
    default: "Goober",
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "assistant.character": {
    group: "assistant",
    type: "name",
    names: ["peanut", "station_cat", "night_owl", "engine", "robot"],
    default: "peanut",
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "assistant.color": {
    group: "assistant",
    type: "name",
    names: [
      "rose",
      "lilac",
      "periwinkle",
      "sky",
      "mint",
      "sage",
      "sand",
      "grey",
    ],
    default: "sand",
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "assistant.model": {
    group: "assistant",
    type: "model",
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "assistant.manner": {
    group: "assistant",
    type: "text",
    most: 2000,
    lines: true,
    empty: true,
    default: "Short and friendly. Tell me what you did, not how.",
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "assistant.tier.look": {
    group: "assistant",
    type: "name",
    names: ["right_away", "ask", "off"],
    default: "right_away",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "assistant.tier.chat": {
    group: "assistant",
    type: "name",
    names: ["ask", "off"],
    default: "ask",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "assistant.tier.make": {
    group: "assistant",
    type: "name",
    names: ["ask", "off"],
    default: "ask",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "assistant.tier.tidy": {
    group: "assistant",
    type: "name",
    names: ["ask", "off"],
    default: "ask",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "assistant.shortcut.app": {
    group: "assistant",
    type: "text",
    most: 64,
    lines: false,
    empty: true,
    default: "Cmd+J",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "assistant.shortcut.global": {
    group: "assistant",
    type: "text",
    most: 64,
    lines: false,
    empty: true,
    default: "",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "mcp.enabled": {
    group: "mcp",
    type: "switch",
    default: false,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  workspaces_root: {
    group: "workspaces",
    type: "text",
    most: 1023,
    lines: false,
    empty: false,
    default: null,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "workspaces.setup_minutes": {
    group: "workspaces",
    type: "number",
    min: 1,
    max: 1440,
    default: 30,
    tool_access: "none",
    user_only: false,
    undoable: true,
  },
  "workspaces.last_choices": {
    group: "workspaces",
    type: "last_choices",
    opens: ["claude", "codex", "terminal", "talk"],
    most: 200,
    tool_access: "none",
    user_only: false,
    undoable: false,
  },
  "links.allowed_sites": {
    group: "links",
    type: "hosts",
    most: 200,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "litellm.address": {
    group: "models",
    type: "text",
    most: 500,
    lines: false,
    empty: false,
    default: null,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "litellm.auth": {
    group: "models",
    type: "name",
    names: ["undecided", "kept", "not_needed"],
    default: "undecided",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "litellm.models": {
    group: "models",
    type: "models",
    most: 200,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "providers.chatgpt.enabled": {
    group: "models",
    type: "switch",
    default: true,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "providers.claude_plan.enabled": {
    group: "models",
    type: "switch",
    default: false,
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "limits.burst_ask": {
    group: "limits",
    type: "limit",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "limits.daily_stop": {
    group: "limits",
    type: "limit",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "limits.plan.burst_requests": {
    group: "limits",
    type: "limit",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "limits.plan.daily_requests": {
    group: "limits",
    type: "limit",
    tool_access: "none",
    user_only: true,
    undoable: false,
  },
  "onboarding.done": {
    group: "onboarding",
    type: "switch",
    default: false,
    tool_access: "none",
    user_only: false,
    undoable: false,
  },
  "onboarding.tour_seen": {
    group: "onboarding",
    type: "switch",
    default: false,
    tool_access: "none",
    user_only: false,
    undoable: false,
  },
  "ui.last_place": {
    group: "window",
    type: "place",
    screens: ["home", "projects", "agents", "settings"],
    things: ["channel", "project", "session", "agent"],
    tool_access: "none",
    user_only: false,
    undoable: false,
  },
  "ui.folded": {
    group: "window",
    type: "ids",
    most: 2000,
    tool_access: "none",
    user_only: false,
    undoable: false,
  },
} as const satisfies Record<string, SettingInfo>;

export type SettingKey = keyof typeof SETTINGS;

/** What each of them can be, except the spending limits. Those have methods of their own. */
export interface SettingValues {
  "look.palette":
    | "charcoal"
    | "midnight"
    | "spruce"
    | "plum"
    | "paper"
    | "high_contrast"
    | "own";
  "look.own_base": string;
  "look.own_track": string;
  "look.font":
    | "figtree"
    | "inter"
    | "ibm_plex_sans"
    | "atkinson_hyperlegible"
    | "system"
    | `mac:${string}`;
  "look.reading_font":
    | "interface"
    | "figtree"
    | "inter"
    | "ibm_plex_sans"
    | "atkinson_hyperlegible"
    | "system"
    | `mac:${string}`;
  "look.mono":
    | "jetbrains_mono"
    | "fira_code"
    | "ibm_plex_mono"
    | "menlo"
    | `mac:${string}`;
  "look.size": number;
  "look.reading_size": number;
  "look.mono_size": number;
  "look.reading_lines": "tight" | "normal" | "loose";
  "look.mono_lines": "tight" | "normal" | "loose";
  "look.space": "compact" | "roomy";
  "look.strip": "left" | "right" | "top" | "bottom";
  "look.names": "icons" | "icons_and_names";
  "look.session_side": "left" | "right";
  "look.sidebar_width": number;
  "look.home_scene": "rotate" | "valley" | "coast" | "lake" | "none";
  "look.home_animate": boolean;
  "look.waiting_still": boolean;
  "notify.need": boolean;
  "notify.done": boolean;
  "notify.limit": boolean;
  "notify.sound": boolean;
  "tools.build_with": "claude" | "codex" | "opencode" | "pi";
  "tools.warn_above": number;
  "tools.claude.path": string | null;
  "tools.codex.path": string | null;
  "tools.editor":
    | "first"
    | "vscode"
    | "cursor"
    | "zed"
    | "windsurf"
    | "vscode_insiders"
    | "vscodium"
    | "sublime"
    | "intellij"
    | "webstorm"
    | "pycharm"
    | "goland"
    | "rustrover"
    | "rubymine"
    | "phpstorm"
    | "nova"
    | "bbedit"
    | "textmate"
    | "xcode";
  "assistant.name": string;
  "assistant.character":
    | "peanut"
    | "station_cat"
    | "night_owl"
    | "engine"
    | "robot";
  "assistant.color":
    | "rose"
    | "lilac"
    | "periwinkle"
    | "sky"
    | "mint"
    | "sage"
    | "sand"
    | "grey";
  "assistant.model": string | null;
  "assistant.manner": string;
  "assistant.tier.look": "right_away" | "ask" | "off";
  "assistant.tier.chat": "ask" | "off";
  "assistant.tier.make": "ask" | "off";
  "assistant.tier.tidy": "ask" | "off";
  "assistant.shortcut.app": string;
  "assistant.shortcut.global": string;
  "mcp.enabled": boolean;
  workspaces_root: string | null;
  "workspaces.setup_minutes": number;
  "workspaces.last_choices": Record<
    string,
    {
      opens?: "claude" | "codex" | "terminal" | "talk";
      prefix?: string;
      base?: string;
    }
  >;
  "links.allowed_sites": string[];
  "litellm.address": string | null;
  "litellm.auth": "undecided" | "kept" | "not_needed";
  "litellm.models": string[];
  "providers.chatgpt.enabled": boolean;
  "providers.claude_plan.enabled": boolean;
  "onboarding.done": boolean;
  "onboarding.tour_seen": boolean;
  "ui.last_place": string | null;
  "ui.folded": string[];
}
