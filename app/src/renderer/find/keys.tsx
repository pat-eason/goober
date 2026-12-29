// The keys of the field that looks for a text in what is on display. Where nothing is
// to be looked through, they lead to the search for everything.

import { toggleSearch } from "../search/open.ts";
import { useKeys } from "../workarea/keyboard.ts";
import { findable } from "./places.ts";

const step = (by: 1 | -1) => () => findable()?.step(by);

export function FindKeys() {
  useKeys(
    {
      find() {
        const it = findable();
        if (it) it.open();
        else toggleSearch();
      },
      find_next: step(1),
      find_before: step(-1),
    },
    false,
  );
  return null;
}
