/**
 * Open links to other places in the user's browser.
 *
 * A page may connect to nothing but the app, and that includes following a
 * link: Chromium would stop it before the main process is asked, and show an
 * error where the app was. Opening a window is always put to the main process.
 * It opens none, and hands the address on if it is one that may be.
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
      window.open(link.href);
    });
}
