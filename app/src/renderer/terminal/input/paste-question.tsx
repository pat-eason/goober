import { Confirm } from "../../settings/parts/confirm.tsx";
import { type Paste, previewOf } from "./paste.ts";

/** Shows a paste before the program gets it. */
export function PasteQuestion({
  paste,
  into,
  insert,
  close,
}: {
  paste: Paste;
  /** What the user knows the terminal by that gets it. */
  into: string;
  insert: () => void;
  close: () => void;
}) {
  const { lines, removed, hidden } = paste;
  const { shown, more } = previewOf(paste);
  return (
    <Confirm
      title={lines > 1 ? `Paste ${count(lines)} lines?` : "Paste this?"}
      action="Paste"
      run={async () => insert()}
      close={close}
    >
      <p>
        It goes to{" "}
        <strong>
          <bdi>{into}</bdi>
        </strong>
        . A shell runs each line as soon as it gets it, unless it knows that
        this is a paste.
      </p>
      {removed > 0 && (
        <p>
          {removed === 1
            ? "One control character was taken out. A program could have taken it for a key."
            : `${count(removed)} control characters were taken out. A program could have taken them for keys.`}
        </p>
      )}
      {hidden > 0 && (
        <p>
          It has characters in it that hide or reorder text. They are marked
          with their number below.
        </p>
      )}
      {/* It can be longer than its box, so the keyboard has to reach it. */}
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: see above. */}
      <section className="terminal-paste" aria-label="The text" tabIndex={0}>
        <pre className="code" dir="ltr">
          {shown}
        </pre>
      </section>
      {more && <p className="note">This is the beginning. There is more.</p>}
    </Confirm>
  );
}

const count = (number: number) => number.toLocaleString("en");
