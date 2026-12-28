import { useEffect, useState } from "react";
import { Icon } from "../../shell/icons.tsx";
import {
  announce,
  dismiss,
  keepFocus,
  type MessageLink,
  useMessages,
} from "./messages.ts";
import { Button, ButtonLink, useAction } from "./parts.tsx";

/** Long enough to decide on what it offers, which can also be done elsewhere. */
const STAYS = 20_000;
/** Without an offer, long enough to notice it and to read it slowly. */
const readIn = (text: string): number =>
  Math.min(STAYS, 5_000 + 60 * text.length);
/** More than two lines beside the buttons. */
const LONG = 160;

/**
 * Messages at the bottom of the window. This is there from the start, because a
 * live region is only followed if it was known before the text came.
 */
export function Toasts() {
  const { shown, said } = useMessages();
  return (
    <>
      <p className="unseen" role="status">
        {said && <span key={said.number}>{said.text}</span>}
      </p>
      {shown && (
        <Toast
          key={shown.number}
          text={shown.text}
          undo={shown.undo}
          link={shown.link}
        />
      )}
    </>
  );
}

function Toast({
  text,
  undo,
  link,
}: {
  text: string;
  undo: (() => Promise<unknown>) | undefined;
  link: MessageLink | undefined;
}) {
  const [held, setHeld] = useState(false);
  const { busy, problem, run } = useAction();
  useEffect(() => {
    if (held || problem !== undefined) return;
    const hasOffer = undo !== undefined || link !== undefined;
    const timer = setTimeout(dismiss, hasOffer ? STAYS : readIn(text));
    return () => clearTimeout(timer);
  }, [held, problem, text, undo, link]);
  const leave = () => {
    dismiss();
    keepFocus();
  };
  return (
    <section
      className="toast"
      data-long={text.length > LONG || undefined}
      aria-label="Message"
      onPointerEnter={() => setHeld(true)}
      onPointerLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={() => setHeld(false)}
    >
      <p>{problem ?? text}</p>
      {undo && problem === undefined && (
        <Button
          busy={busy}
          onClick={async () => {
            if (!(await run(undo))) return;
            leave();
            announce("Undone.");
          }}
        >
          Undo
        </Button>
      )}
      {link && (
        <ButtonLink
          href={link.href}
          onClick={() => {
            link.go?.();
            dismiss();
          }}
        >
          {link.label}
        </ButtonLink>
      )}
      <Button weight="quiet" aria-label="Close this message" onClick={leave}>
        <Icon>
          <path d="M4 4l8 8M12 4l-8 8" />
        </Icon>
      </Button>
    </section>
  );
}
