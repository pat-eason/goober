// What the app copies, for tests. None of them may touch the real clipboard.

import type { Page } from "@playwright/test";

/**
 * What would go to the clipboard from now on. The one of whoever runs this stays
 * as it is, so call it before anything that copies.
 */
export async function watchCopies(
  page: Page,
): Promise<() => Promise<string[]>> {
  await page.evaluate(() => {
    const copies: string[] = [];
    Object.assign(window, { copies, canCopy: true });
    document.execCommand = (command) => {
      const { canCopy } = window as unknown as { canCopy: boolean };
      if (command === "copy" && canCopy)
        copies.push(getSelection()?.toString() ?? "");
      return canCopy;
    };
  });
  return () =>
    page.evaluate(() => (window as unknown as { copies: string[] }).copies);
}
