import { Menu, type MenuItemConstructorOptions } from "electron";
import { type MenuChoice, TAB_CHOICES } from "../preload/api.ts";

/**
 * The default menu offers reloading and the developer tools, and links to
 * Electron's website. This one has what the app has.
 *
 * The way back to the standard look is here because macOS draws this menu, so
 * it can be read when the window can't. The page listens for the same keys and
 * hears of them first. See appearance/change.ts.
 */
export function setMenu(
  development: boolean,
  choose: (choice: MenuChoice) => void,
): void {
  // As macOS has it, with the settings where every app has them.
  const own: MenuItemConstructorOptions[] = [
    { role: "about" },
    { type: "separator" },
    {
      id: "settings",
      label: "Settings…",
      accelerator: "Command+,",
      click: () => choose("settings"),
    },
    { type: "separator" },
    { role: "services" },
    { type: "separator" },
    { role: "hide" },
    { role: "hideOthers" },
    { role: "unhide" },
    { type: "separator" },
    { role: "quit" },
  ];
  const file: MenuItemConstructorOptions[] = [
    {
      id: "new-session",
      label: "New session",
      accelerator: "Command+N",
      click: () => choose("new_session"),
    },
    {
      id: "search",
      label: "Search",
      accelerator: "Command+K",
      click: () => choose("search"),
    },
  ];
  // What macOS has in every app, with what looks for a text.
  const edit: MenuItemConstructorOptions[] = [
    { role: "undo" },
    { role: "redo" },
    { type: "separator" },
    { role: "cut" },
    { role: "copy" },
    { role: "paste" },
    { role: "pasteAndMatchStyle" },
    { role: "delete" },
    { role: "selectAll" },
    { type: "separator" },
    {
      id: "find",
      label: "Find…",
      accelerator: "Command+F",
      click: () => choose("find"),
    },
    {
      id: "find-next",
      label: "Find next",
      accelerator: "Command+G",
      click: () => choose("find_next"),
    },
    {
      id: "find-before",
      label: "Find previous",
      accelerator: "Shift+Command+G",
      click: () => choose("find_before"),
    },
  ];
  const view: MenuItemConstructorOptions[] = [
    // The page hears of the keys first. A field there that uses them keeps them.
    {
      id: "home",
      label: "Home",
      accelerator: "Shift+Command+H",
      click: () => choose("home"),
    },
    {
      id: "running",
      label: "Everything that runs",
      accelerator: "Shift+Command+R",
      click: () => choose("running"),
    },
    {
      id: "back",
      label: "Back",
      accelerator: "Command+[",
      click: () => choose("back"),
    },
    {
      id: "forward",
      label: "Forward",
      accelerator: "Command+]",
      click: () => choose("forward"),
    },
    // The page does what these two and the tabs are for: see workarea/keys.ts.
    {
      id: "next-session",
      label: "Next session",
      accelerator: "Control+Tab",
      click: () => choose("next_session"),
    },
    {
      id: "previous-session",
      label: "Previous session",
      accelerator: "Control+Shift+Tab",
      click: () => choose("previous_session"),
    },
    {
      id: "go-to-tab",
      label: "Go to tab",
      submenu: TAB_CHOICES.map((choice, at) => ({
        id: choice.replace("_", "-"),
        label: choice === "last_tab" ? "Last tab" : `Tab ${at + 1}`,
        accelerator: `Command+${at + 1}`,
        click: () => choose(choice),
      })),
    },
    {
      id: "next-waiting",
      label: "Next thing that waits for you",
      accelerator: "Command+U",
      click: () => choose("next_waiting"),
    },
    { type: "separator" },
    {
      id: "standard-look",
      label: "Back to the standard look",
      accelerator: "Alt+Command+0",
      click: () => choose("standard_look"),
    },
    { type: "separator" },
    { role: "togglefullscreen" },
  ];
  if (development)
    view.push(
      { type: "separator" },
      { role: "reload" },
      { role: "toggleDevTools" },
    );
  const help: MenuItemConstructorOptions[] = [
    { id: "guide", label: "How Goober works", click: () => choose("guide") },
  ];
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      { role: "appMenu", submenu: own },
      { label: "File", submenu: file },
      { role: "editMenu", submenu: edit },
      { label: "View", submenu: view },
      { role: "windowMenu" },
      { role: "help", submenu: help },
    ]),
  );
}
