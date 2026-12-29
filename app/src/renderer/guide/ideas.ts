// What Goober's own words mean. The page, the search and the links on other screens
// all take an idea from here.
//
// To add one, write it down here, in the order in which somebody needs it, and give it
// a place on the page in chapters.ts. Every sentence has to be true in the app as it
// is: an idea comes with the part that it is about, and not before.

import { placeOf } from "../nav/places.ts";
import { addressOf } from "../shell/routes.ts";
import {
  BASE,
  CHANNEL,
  COMMAND,
  DONE_WHEN,
  FILE,
  FINCH,
  FOLDER,
  OTHER,
  OTHER_TOOL,
  OWN_FOLDER,
  PLANNER,
  PROJECT,
  REPOSITORY,
  SESSIONS,
  SKILL,
  TASK,
  TOOL,
} from "./example.ts";

export const GUIDE = "guide";
export const GUIDE_NAME = "How Goober works";

export interface Idea {
  /** In its address, so it stays the same from version to version. */
  id: string;
  name: string;
  /** What somebody asks who doesn't know it: in links and in the search. */
  asks: string;
  /** Other words for it that somebody may look for, besides its name. */
  words: readonly string[];
  /** The idea in one sentence. In all of these, code is between backticks. */
  says: string;
  example: string;
  /** What else is good to know. */
  know: readonly string[];
  /** Where it is in the app. It leads there and changes nothing. */
  place: { label: string; href: string };
}

/** More than that is a manual. */
export const MOST_TO_KNOW = 3;

const PROJECTS_PLACE = {
  label: "Open your projects",
  href: placeOf.everything,
};
const NEW_SESSION_PLACE = {
  label: "New session",
  href: placeOf.newSession(),
};

export const IDEAS = [
  {
    id: "change",
    name: "From question to change",
    asks: "How does a question become a change?",
    words: ["workflow", "from idea to code"],
    says: "You talk with agents until you know what to build, and then a coding tool on your Mac builds it.",
    example: `A cart total is a cent off. ${PLANNER.name} finds out why, you save one task, and ${TOOL} fixes it.`,
    know: [
      "Agents talk and plan. Coding tools change files.",
      "You check what a coding tool gets before a handoff starts.",
      "The change stays on the project's branch. What happens with it is up to you.",
    ],
    place: { label: "Go to Home", href: placeOf.home },
  },
  {
    id: "channel",
    name: "Channel",
    asks: "What is a channel?",
    words: ["channels"],
    says: "A channel is a group of projects that belong together.",
    example: `${CHANNEL.name} has “${PROJECT.name}” and “${OTHER.name}”.`,
    know: ["Its own agents come first when you begin a session in it."],
    place: PROJECTS_PLACE,
  },
  {
    id: "project",
    name: "Project",
    asks: "What is a project?",
    words: ["projects"],
    says: "A project is one piece of work with a branch and a folder of its own.",
    example: `“${PROJECT.name}” is about one mistake in the repository \`${REPOSITORY}\`.`,
    know: [
      "Name it after what should come out of it, not after the repository.",
    ],
    place: { label: "New project", href: placeOf.newProject() },
  },
  {
    id: "session",
    name: "Session",
    asks: "What is a session?",
    words: ["sessions", "conversations"],
    says: "A session is one conversation in a project, and a project can have many.",
    example: `“${SESSIONS[0]}” came first, and then “${SESSIONS[1]}”.`,
    know: [
      "All sessions of a project use the same branch and the same files.",
      "Each one has a plan of its own.",
    ],
    place: NEW_SESSION_PLACE,
  },
  {
    id: "checkout",
    name: "Your checkout and the project's folder",
    asks: "What happens to my own checkout?",
    words: ["worktrees", "project folder", "own branch"],
    says: "A project gets its own folder and branch, so your own checkout stays exactly as it is.",
    example: `You are on \`${BASE}\` in \`${OWN_FOLDER}\`. The project works in \`${FOLDER}\`.`,
    know: [
      "Both belong to the same repository, so you merge the branch as you always do.",
      "It keeps files apart, and it is no sandbox. Programs in there can still reach your other files.",
      "If you choose a folder and not a repository, the work happens right in that folder.",
    ],
    place: {
      label: "See where they are kept",
      href: addressOf("settings", "workspaces"),
    },
  },
  {
    id: "agents",
    name: "Agents",
    asks: "What is an agent?",
    words: [],
    says: "Agents think, answer and plan with you, and they never change files or run commands.",
    example: `${PLANNER.name} answers first. Then you ask ${FINCH.name} what speaks against it.`,
    know: [
      "Each one has a name, a model and a personality that you choose.",
      "One of them answers unless you mention another. The channel says who.",
      "You choose for each project whether they can read its files.",
    ],
    place: { label: "Open your agents", href: placeOf.agents },
  },
  {
    id: "coding-tools",
    name: "Coding tools",
    asks: "What is a coding tool?",
    words: ["coding agents", "who writes the code"],
    says: `Coding tools such as ${TOOL} and ${OTHER_TOOL} write the code, in a terminal that you can watch.`,
    example: `${TOOL} changes \`${FILE}\` and asks whether it may run \`${COMMAND}\`.`,
    know: [
      "You answer in its terminal. Goober never answers for you.",
      "It is the program on your Mac, with your own sign-in.",
      "Goober shows you what it changed, line by line.",
    ],
    place: { label: "Open Coding tools", href: placeOf.tools },
  },
  {
    id: "plan",
    name: "The plan",
    asks: "What is a plan?",
    words: ["plans", "tasks", "task list", "handoff", "hand off"],
    says: "The plan of a session keeps what you agreed on: documents, decisions and tasks.",
    example: `Task #1 is “${TASK}”. It is done when ${DONE_WHEN}.`,
    know: [
      "Agents can suggest a task. It is in the plan once you add it.",
      "When you hand the plan off, you see every word that the coding tool gets.",
    ],
    place: PROJECTS_PLACE,
  },
  {
    id: "threads",
    name: "Threads",
    asks: "What is a thread?",
    words: ["side question", "recap"],
    says: "A thread takes a side question out of a conversation, and you decide what comes back.",
    example: `You ask ${FINCH.name} whether refunds round the same way, and bring back one sentence.`,
    know: [
      "It can begin at any message, and it knows what was said until then.",
      "Bring back a recap or all of it, go on in a new session, or let it go.",
      "Until then, nobody in the conversation knows what is said in it.",
    ],
    place: PROJECTS_PLACE,
  },
  {
    id: "waiting",
    name: "What waits for you",
    asks: "Where is what waits for me?",
    words: ["waiting", "inbox", "needs me"],
    says: "Whatever needs you is counted at the top of every screen and listed on Home.",
    example: `${TOOL} asks for a yes and stops until it has one. ${OTHER_TOOL} works on.`,
    know: [
      "⌘U leads to the next one, from everywhere.",
      "“Waiting” needs something from you. “To look at” is over and can wait.",
    ],
    place: { label: "See it on Home", href: placeOf.home },
  },
  {
    id: "at-and-slash",
    name: "@ and /",
    asks: "What are @ and / for?",
    words: ["mentions", "at sign", "slash", "skills", "name a file"],
    says: "Type @ in a message to ask a certain agent or name a file, and / at its beginning to use a skill.",
    example: `Only ${FINCH.name} is asked, and gets \`${SKILL}\` with it. Your team wrote that down once.`,
    know: [
      "A skill's text goes to the agent's provider with your message, and nothing in it is run.",
      "Mention somebody who isn't in the session, and Goober offers to add them.",
      "In a session, / also has what you can do there, such as starting a thread.",
    ],
    place: NEW_SESSION_PLACE,
  },
] as const satisfies readonly Idea[];

export type IdeaId = (typeof IDEAS)[number]["id"];

const byId = new Map<string, Idea>(IDEAS.map((idea) => [idea.id, idea]));

/** Undefined for an address that no idea has. */
export const ideaAt = (id: string | undefined): Idea | undefined =>
  byId.get(id ?? "");

export const ideaOf = (id: IdeaId): Idea => byId.get(id) as Idea;

/** The page from its beginning, or at one of the ideas. */
export const guideAt = (id?: IdeaId | string): string =>
  id === undefined ? addressOf(GUIDE) : addressOf(GUIDE, id);
