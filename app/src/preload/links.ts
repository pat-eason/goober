import { ipcRenderer } from "electron";
import { CHANNEL } from "./api.ts";

/**
 * Open links to other places in the user's browser, when it was the user who
 * clicked.
 *
 * A page may connect to nothing but the app, and that includes following a
 * link: Chromium would show an error where the app was. So the page never
 * follows one. Whether it goes to the browser is decided here, where the page
 * cannot reach: a script that calls `click()`, or makes up an event, has not
 * been clicked by anybody. Pressing Enter on a link is a click too.
 */
export function openLinksOutside(): void {
  for (const kind of ["click", "auxclick"] as const)
    window.addEventListener(kind, (event) => {
      const link = event
        .composedPath()
        .find((each) => each instanceof HTMLAnchorElement);
      if (event.defaultPrevented || !link?.href) return;
      // The right button asks for a menu and not for the page.
      if (link.origin === window.location.origin || event.button === 2) return;
      event.preventDefault();
      if (event.isTrusted && navigator.userActivation.isActive)
        ipcRenderer.send(CHANNEL.openLink, link.href, link.dataset.from);
    });
}
