// Ids for the parts of a layout, which the app makes itself. They have the form
// of all ids in Goober: the time, and then what nobody can guess.

import type { NewIds } from "../layout/plan-drop.ts";

const LETTERS = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

export function newId(): string {
  const random = crypto.getRandomValues(new Uint8Array(16));
  let time = Date.now();
  let start = "";
  for (let place = 0; place < 10; place++) {
    start = LETTERS.charAt(time % 32) + start;
    time = Math.floor(time / 32);
  }
  return start + [...random].map((it) => LETTERS.charAt(it % 32)).join("");
}

export const newIds = (): NewIds => ({ split: newId(), stack: newId() });
