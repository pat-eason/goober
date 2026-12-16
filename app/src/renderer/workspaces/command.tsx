// The setup command: all of it, with every character that somebody could hide in
// it. It is the one text that Goober runs in a shell, so nobody may be shown
// less than what runs.

import { marked } from "../identifiers/names.tsx";

/** A line break and a tab are what they look like. Anything else is marked. */
export const markedCommand = (command: string): string =>
  command.replace(/[^\n\t]+/g, marked);

/** It is never cut: a long one wraps and makes the page longer. */
export function Command({ of, label }: { of: string; label: string }) {
  return (
    <figure className="command-figure" aria-label={label}>
      <pre className="command" dir="ltr">
        {markedCommand(of)}
      </pre>
    </figure>
  );
}

/**
 * Below a field with a command in it, when the field can't show all of it. The
 * engine doesn't take such a command.
 */
export function HiddenIn({ command }: { command: string }) {
  if (markedCommand(command) === command) return null;
  return (
    <div className="stack" role="status">
      <p className="note">
        Something in this command can't be seen in the field. Here it is marked:
      </p>
      <Command of={command} label="The command with hidden characters marked" />
    </div>
  );
}
