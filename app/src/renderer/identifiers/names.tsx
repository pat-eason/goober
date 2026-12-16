// Names and texts that somebody wrote. They are shown as text and never as
// markup, and they cannot disturb what is around them: a name in a script that
// runs from right to left stays in its place.

import type { StoredText } from "@goober/protocol";

/** Said in place of a text that was deleted for good. */
const DELETED = "Deleted name";

/** As part of a sentence, with marks that keep its direction to itself. */
export function plainName(
  name: StoredText | null | undefined,
  none = "Untitled",
): string {
  if (name === "purged") return DELETED;
  return name ? `⁨${name.text}⁩` : none;
}

/**
 * Where there is little room the style of the place cuts it. All of it is in
 * the page for a screen reader, and in the tooltip.
 */
export function Name({
  of,
  none = "Untitled",
}: {
  of: StoredText | null | undefined;
  none?: string;
}) {
  if (of === "purged")
    return (
      <span className="name purged" title="Its name was deleted for good">
        {DELETED}
      </span>
    );
  if (!of) return <span className="name untitled">{none}</span>;
  return (
    <bdi className="name" title={of.text}>
      {of.text}
    </bdi>
  );
}

/** What a text field starts with. */
export const written = (text: StoredText | null | undefined): string =>
  text && text !== "purged" ? text.text : "";

/** Controls, what joins or reorders the text around it, and what is blank. */
const HIDDEN =
  /[\p{Cc}\p{Cf}\p{Co}\p{Cn}\p{Zl}\p{Zp}ᅟᅠ⠀ㅤﾠ]|\p{Variation_Selector}/gu;

/** Show characters in a path that would show nothing, or something else. */
export const marked = (path: string): string =>
  path.replace(
    HIDDEN,
    (each) =>
      `[U+${(each.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}]`,
  );

/** The path of a folder, as it is on the drive. */
export function FolderPath({ of }: { of: StoredText }) {
  if (of === "purged")
    return <span className="purged">Deleted, so nobody knows it</span>;
  return <bdi className="code path">{marked(of.text)}</bdi>;
}
