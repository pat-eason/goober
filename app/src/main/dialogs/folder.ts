import { BrowserWindow, dialog, type WebContents } from "electron";

/**
 * Let the user choose a folder in a dialog of the system on top of their window.
 * Null when they close it. The path is the one thing that a page learns about
 * the disk, and only about the folder that was chosen.
 *
 * The same dialog is for the folder of a project, for a repository, and for the
 * place of new workspaces. It says nothing about which, because a page could
 * only tell it with words of its own, and those don't belong in a dialog of the
 * system. What it is for is on the button that opened it.
 */
export async function chooseFolder(
  contents: WebContents,
): Promise<string | null> {
  const window = BrowserWindow.fromWebContents(contents);
  if (window === null) return null;
  const { canceled, filePaths } = await dialog.showOpenDialog(window, {
    message: "Choose a folder",
    buttonLabel: "Use this folder",
    properties: ["openDirectory", "createDirectory"],
  });
  const [path, ...more] = filePaths;
  return canceled || path === undefined || more.length > 0 ? null : path;
}
