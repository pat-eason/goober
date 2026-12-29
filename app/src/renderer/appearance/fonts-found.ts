/**
 * The fonts whose names have each of the words, those first that begin with what
 * was typed. Otherwise they stay in their order.
 */
export function matching<T extends { name: string }>(
  fonts: readonly T[],
  text: string,
): readonly T[] {
  const plain = (it: string) =>
    it.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
  const words = plain(text).split(/\s+/).filter(Boolean);
  if (words.length === 0) return fonts;
  const start = words.join(" ");
  const found = fonts.filter(({ name }) =>
    words.every((word) => plain(name).includes(word)),
  );
  const begins = (font: T) => plain(font.name).startsWith(start);
  return [...found.filter(begins), ...found.filter((font) => !begins(font))];
}
