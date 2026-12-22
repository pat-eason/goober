// Copying, for every part of the app that offers it.
//
// The page has no permission for the clipboard and asks for none: whoever has it
// can also read what the user copied somewhere else. What is here does the same as
// Command and C with a marked text. The browser lets it through only while the
// user presses something, and it can only write.

import { useEffect, useState } from "react";
import { Icon } from "../../shell/icons.tsx";
import { announce, toast } from "./messages.ts";
import { Button } from "./parts.tsx";

/** Whether all of the field is on the clipboard now. It stays marked. */
export function copyField(
  field: HTMLInputElement | HTMLTextAreaElement | null,
): boolean {
  field?.select();
  return document.execCommand("copy");
}

/** The same for a text that is in no field, with one that is there for a moment. */
function copyText(text: string, button: HTMLElement): boolean {
  const field = document.createElement("textarea");
  field.className = "unseen copy-field";
  field.readOnly = true;
  field.tabIndex = -1;
  field.value = text;
  // Beside the button, so that the keyboard never leaves the message that both
  // are in. Its buttons are there only as long as it has it.
  button.after(field);
  const done = copyField(field);
  button.focus({ preventScroll: true });
  field.remove();
  return done;
}

/** How long the button says it. */
const SAYS_MS = 4_000;

const COPIED = "Copied";
const NAMED = "Copied with hidden characters shown";

/**
 * `what` is asked once somebody presses it. `named` is whether hidden characters
 * are in the text, each as its name. With a `word` the button shows that and no
 * picture, for a place where a picture could be taken for a part of the text.
 */
export function CopyButton({
  label,
  word,
  what,
}: {
  label: string;
  word?: string;
  what: () => { text: string; named: boolean };
}) {
  const [said, setSaid] = useState<{ text: string }>();
  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => setSaid(undefined), SAYS_MS);
    return () => clearTimeout(timer);
  }, [said]);
  return (
    <Button
      weight="quiet"
      aria-label={said ? undefined : label}
      title={label}
      data-copies=""
      onClick={({ currentTarget }) => {
        const { text, named } = what();
        if (!copyText(text, currentTarget)) {
          setSaid(undefined);
          toast({
            text: "Not copied. Mark the text and press Command and C.",
          });
          return;
        }
        const words = named ? NAMED : COPIED;
        setSaid({ text: words });
        announce(`${words}.`);
      }}
    >
      {word !== undefined ? (
        <span aria-hidden={said !== undefined}>{word}</span>
      ) : said ? (
        <CopiedIcon />
      ) : (
        <CopyIcon />
      )}
      {said && <span className="copy-said">{said.text}</span>}
    </Button>
  );
}

const CopyIcon = () => (
  <Icon>
    <path d="M6 5.500h7v8H6zM10 5.500v-3H3v8h3" />
  </Icon>
);

const CopiedIcon = () => (
  <Icon>
    <path d="M3 8.500 6.500 12 13 4.500" />
  </Icon>
);
