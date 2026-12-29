// Where a text is in another one, whichever letters are capitals.

/**
 * In small letters, and as long as it was: a few letters get longer, and then
 * nothing after them would be where it is. Those stay as they are.
 */
export function folded(text: string): string {
  const small = text.toLowerCase();
  if (small.length === text.length) return small;
  let same = "";
  for (const each of text) {
    const it = each.toLowerCase();
    same += it.length === each.length ? it : each;
  }
  return same;
}

/** Where each one begins, from the first on. None begins inside of another. */
export function placesOf(text: string, wanted: string): number[] {
  const places: number[] = [];
  if (wanted === "") return places;
  const [all, one] = [folded(text), folded(wanted)];
  let at = all.indexOf(one);
  while (at >= 0) {
    places.push(at);
    at = all.indexOf(one, at + one.length);
  }
  return places;
}
