// The user's own editor: which one it is, and opening something with it. Only for
// what they press. Which editors there are is the engine's to know.

import type { EditorInfo } from "@goober/protocol";
import { useEffect } from "react";
import { create } from "zustand";
import { explain, hasCode } from "../nav/data/problems.ts";
import { useSetting } from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";

/** Somebody who has just installed one wants to see it. */
const KEEPS_MS = 60_000;

const useFound = create<{ items?: readonly EditorInfo[] }>()(() => ({}));

let asked = 0;

function look(): void {
  if (asked > 0 && Date.now() - asked < KEEPS_MS) return;
  asked = Date.now();
  call("editors.list", {}).then(
    ({ items }) => useFound.setState({ items }),
    () => {
      asked = 0;
    },
  );
}

/** Those on this Mac. Undefined until that is known. */
export function useEditors(): readonly EditorInfo[] | undefined {
  useEffect(look, []);
  return useFound(({ items }) => items);
}

/** The one that is meant: what the user has chosen, or else the first. */
export const editorOf = (
  items: readonly EditorInfo[],
  chosen: string | undefined,
): EditorInfo | undefined => items.find(({ id }) => id === chosen) ?? items[0];

export const useEditor = (): EditorInfo | undefined =>
  editorOf(useEditors() ?? [], useSetting("tools.editor"));

/** The words for when it didn't open. */
export function whyNot(error: unknown, { name }: EditorInfo): string {
  if (hasCode(error, "editor_not_found"))
    return `${name} isn't on this Mac any more.`;
  if (hasCode(error, "editor_did_not_open"))
    return `macOS didn't open ${name}. Try to open it yourself once.`;
  if (hasCode(error, "file_not_found"))
    return "There is no file with this name any more.";
  if (hasCode(error, "file_is_link"))
    return "This is a link, and Goober doesn't follow links.";
  return explain(error);
}

interface Wanted {
  editor: EditorInfo;
  folder: string;
  path: string | undefined;
}

const useWanted = create<{ wanted?: Wanted | undefined }>()(() => ({}));

/** What waits for the user to say that the editor may run what is in there. */
export const useQuestion = (): Wanted | undefined =>
  useWanted(({ wanted }) => wanted);
/** With a yes or without. */
export const answered = (): void => useWanted.setState({ wanted: undefined });

/**
 * A file of this folder of a project, or all of it without a `path`. `mayRun` is
 * the user's answer to what question.tsx says.
 */
export async function openInEditor(
  editor: EditorInfo,
  folder: string,
  path?: string,
  mayRun = false,
): Promise<void> {
  const of = path === undefined ? {} : { path };
  try {
    await call("editors.open", {
      editor: editor.id,
      workspace_id: folder,
      ...of,
      ...(mayRun && { may_run: true }),
    });
  } catch (error) {
    if (hasCode(error, "editor_may_run")) {
      useWanted.setState({ wanted: { editor, folder, path } });
      return;
    }
    if (hasCode(error, "editor_not_found")) {
      asked = 0;
      look();
    }
    toast({ text: whyNot(error, editor) });
  }
}
