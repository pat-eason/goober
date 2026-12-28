// Names and texts that somebody wrote. They are shown as text and never as
// markup, and they cannot disturb what is around them: a name in a script that
// runs from right to left stays in its place.

import type { Session, StoredText } from "@goober/protocol";
import { unhidden } from "../shell/hidden.ts";

/** Said in place of a text that was deleted for good. */
const DELETED = "Deleted name";

/** As part of a sentence, with marks that keep its direction to itself. */
export function plainName(
  name: StoredText | null | undefined,
  none = "Untitled",
): string {
  if (name === "purged") return DELETED;
  return name ? `\u2068${name.text}\u2069` : none;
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

/** What a session or a thread is known by. Undefined for one that is gone. */
type Known = Pick<Session, "title" | "first_words"> | undefined;

/** How it began, if it has no title. A message can have anything in it. */
export const beginning = (of: Known): string =>
  of?.title ? "" : marked(of?.first_words ?? "");

/**
 * What a session is called, everywhere: its title, or else how the user began
 * it. Only where nothing was said it is untitled. In a sentence what was said is
 * quoted, so that it doesn't run into the rest. For a thread the same, with
 * `none` for one in which nothing was said.
 */
export function SessionName({
  of,
  none = "Untitled session",
  quoted = false,
}: {
  of: Known;
  none?: string;
  quoted?: boolean;
}) {
  const words = beginning(of);
  if (words === "") return <Name of={of?.title} none={none} />;
  const quote = quoted ? '"' : "";
  return (
    <>
      {quote}
      <bdi className="name" title={words}>
        {words}
      </bdi>
      {quote}
    </>
  );
}

/** As part of a sentence, where what was said has to look like it. */
export function plainSession(
  session: Known,
  none = "Untitled session",
): string {
  const words = beginning(session);
  return words === ""
    ? plainName(session?.title, none)
    : `"\u2068${words}\u2069"`;
}

/**
 * Whether a session is called like its project, as the one is that began with it.
 * Where both names would stand side by side, once is enough.
 */
export const isNamesake = (
  session: Known,
  project: { name: StoredText | null } | undefined,
): boolean => {
  const title = written(session?.title);
  return title !== "" && title === written(project?.name);
};

/** What a text field starts with. */
export const written = (text: StoredText | null | undefined): string =>
  text && text !== "purged" ? text.text : "";

/**
 * The name of something on the drive or in git: a path, a branch, a file. It can
 * have a line break in it, and that is shown as well.
 */
export const marked = (name: string): string => unhidden(name, "");

/** The path of a folder, as it is on the drive. */
export function FolderPath({ of }: { of: StoredText }) {
  if (of === "purged")
    return <span className="purged">Deleted, so nobody knows it</span>;
  return <bdi className="code path">{marked(of.text)}</bdi>;
}
