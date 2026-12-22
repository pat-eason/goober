// What a tool has to be told to trust before it reports anything. The engine
// says it, with the code that passes it to the tool. Nothing here puts a command
// together, so what is shown can't be another one than what runs.

import type { CodingToolHooks } from "@goober/protocol";
import { type Answer, useAnswer } from "../nav/data/answer.ts";
import { call } from "../shell/engine.ts";
import type { Runnable } from "./names.ts";

const read: Readonly<Record<Runnable, () => Promise<CodingToolHooks>>> = {
  claude: () => call("coding_tool.hooks", { tool: "claude" }),
  codex: () => call("coding_tool.hooks", { tool: "codex" }),
};

export const useHooks = (tool: Runnable): Answer<CodingToolHooks> =>
  useAnswer(read[tool]).answer;
