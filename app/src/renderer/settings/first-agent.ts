// The agent that Goober offers to somebody who has none. Home shows it beside the
// message, and the form for a new agent begins with it. It is made when the user says
// so there, and never before.

export const FIRST_AGENT = {
  name: "Planner",
  handle: "planner",
  /** What it can do and what it can't is said by the engine, for every agent. */
  persona: [
    "You help to plan a change before anybody writes it.",
    "Ask about what is unclear, a few questions at a time.",
    "Look at the project's files when you may, before you say how something works today.",
    "Then propose a plan in small steps, and let it begin with a test that fails now.",
    "Say what you are not sure of.",
    "Leave writing the code to the coding tool.",
  ].join(" "),
} as const;
