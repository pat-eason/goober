// The last look at what goes to a coding tool: all of it, word for word, who gets
// it, and what happens then. Nothing goes without the button on it, and that only
// sends what is on display.
//
// It is for the comments on a change, and for any other text of the user's: see
// `askToSendText`. That one can still be changed here.

import type { ReviewPreview } from "@goober/protocol";
import {
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { StartButton } from "../../handoff/start-button.tsx";
import { useTime } from "../../inbox/state.tsx";
import { explain, hasCode } from "../../nav/data/problems.ts";
import { copyField } from "../../settings/parts/copy.tsx";
import { announce, keepFocus, toast } from "../../settings/parts/messages.ts";
import { Button, Problem } from "../../settings/parts/parts.tsx";
import { momentOf } from "../../tasks/when.ts";
import { useTerminals } from "../../terminal/data.ts";
import { nameOf } from "../../tools/names.ts";
import { titleOfRun } from "../../workarea/kinds/coding-run.tsx";
import { SOME_TOOL } from "../words.ts";
import { type Asking, stopAsking, useAsking, type What } from "./asking.ts";
import { usePreview } from "./preview.ts";
import {
  idOf,
  type Recipient,
  targetOf,
  toolOf,
  useHeldRecipient,
} from "./recipient.ts";
import { sayItWaits } from "./say-waits.ts";
import { sayCopied, sendShown, showTerminal } from "./send.ts";
import { CommentsText, NoteText } from "./text.tsx";
import {
  BEGINS,
  BY_HAND,
  HOW,
  keysIn,
  LOOK,
  leftOutCount,
  noQuotes,
  SENT,
  STUCK,
  sendTo,
  TYPED,
  tooMuch,
} from "./words.ts";
import "./send.css";

export function SendDialog() {
  const asking = useAsking();
  return asking && <LastLook key={asking.time} {...asking} />;
}

const NOBODY: ReadonlySet<string> = new Set();

const say = (error: unknown) => toast({ text: explain(error) });

/** What was shown isn't so any more. The page shows it as it is now. */
const isOld = (error: unknown): boolean =>
  hasCode(error, "preview_stale") ||
  hasCode(error, "preview_over") ||
  hasCode(error, "conversation_changed");

const whoIs = (tool: string | undefined): string =>
  tool === undefined ? SOME_TOOL : nameOf(tool);

function LastLook({ what: wanted, then, time, ...where }: Asking) {
  const { project, folder, session } = where;
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  const says = `${id}-says`;
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    // A text of the user's is there to be read, and to be written on.
    field.current?.focus();
  }, []);

  const [what, setWhat] = useState<What>(wanted);
  const [leftOut, setLeftOut] = useState(NOBODY);
  const { recipients, to, meant, choose } = useHeldRecipient(project, folder);
  const target = useMemo(() => to && targetOf(to, session), [to, session]);
  const run = to?.kind === "run" ? to.run : undefined;
  const { shown, last, lastNote, toCopy, isElsewhere, problem, again } =
    usePreview(folder.id, what, leftOut, target, run);
  /** On its way, or copied. It stays on the page, whatever changes because of it. */
  const [taken, setTaken] = useState<ReviewPreview>();
  const preview = taken ?? shown ?? last;
  /** Nobody gets it before the user has chosen somebody else. */
  const isGone = !taken && meant !== undefined && to === undefined;
  const who = whoIs((meant && toolOf(meant)) ?? preview?.tool);

  const close = () => dialog.current?.close();
  const [refused, setRefused] = useState<string>();
  const send = async () => {
    if (shown === undefined || isTooLong || taken) return;
    setTaken(shown);
    setRefused(undefined);
    try {
      const sent = await sendShown(shown, session);
      close();
      then?.().catch(say);
      if (sent.value.send.state === "queued") sayItWaits(sent, who);
      else toast({ text: SENT.now(who) });
    } catch (error) {
      const why = isOld(error) ? LOOK.changed : explain(error);
      // Whoever has closed the page meanwhile hears of it all the same.
      if (dialog.current?.open !== true) return void toast({ text: why });
      setRefused(why);
      setTaken(undefined);
      // Whatever was wrong, that preview is used up.
      again();
    }
  };

  /** The user has it, and brings it to the tool. */
  const [isCopied, setIsCopied] = useState(false);
  const bringIt = async (preview: ReviewPreview) => {
    setRefused(undefined);
    try {
      await sayCopied(preview);
    } catch (error) {
      setRefused(isOld(error) ? LOOK.copiedOld : explain(error));
      return again();
    }
    then?.().catch(say);
    // The page stays for the way to where it is pasted.
    if (preview.run_id !== null) {
      setTaken(preview);
      return setIsCopied(true);
    }
    close();
    toast({ text: SENT.copied });
  };

  const isNote = what.kind === "note";
  const count = isNote ? 0 : what.ids.length - leftOut.size;
  const isByHand = !isGone && preview?.how === "by_hand";
  // Return sends what is shown, or copies it. Whoever writes here stays there.
  const buttons = useRef<HTMLDivElement>(null);
  const toButton = useCallback(
    () => buttons.current?.querySelector("button")?.focus(),
    [],
  );
  // biome-ignore lint/correctness/useExhaustiveDependencies: it is another button then.
  useEffect(() => {
    if (!isNote || isCopied) toButton();
  }, [isByHand, isNote, isCopied, toButton]);
  const change = (leftOut: ReadonlySet<string>) => {
    setLeftOut(leftOut);
    // What was pressed is gone.
    toButton();
  };
  const isTooLong = preview !== undefined && preview.size > preview.limit;
  const cannotGo = isGone || (!taken && (problem !== undefined || isTooLong));
  const wrong = taken
    ? undefined
    : isGone
      ? LOOK.gone
      : (refused ??
        (problem !== undefined
          ? explain(problem)
          : isTooLong
            ? tooMuch(who, preview, !isNote)
            : undefined));
  const parts = preview?.parts ?? [];
  const sizes = useSizes(dialog);
  useTerminals();
  const title = run && titleOfRun(run);
  return (
    <dialog
      ref={dialog}
      className="dialog send"
      aria-labelledby={id}
      onClose={() => {
        stopAsking(time);
        keepFocus();
      }}
    >
      <h2 id={id}>{isNote ? what.title : sendTo(count, who)}</h2>
      {(recipients.length > 1 || isGone) && !taken ? (
        <Choice
          {...{ recipients, to }}
          choose={(it) => {
            setRefused(undefined);
            choose(it);
          }}
        />
      ) : (
        title !== undefined && (
          <p className="send-title">{LOOK.titled(title)}</p>
        )
      )}
      <p className="soft">{isNote ? LOOK.leadNote : LOOK.lead}</p>
      <div className="send-text">
        {isNote ? (
          <NoteText
            field={field}
            parts={parts}
            was={lastNote}
            text={what.text}
            write={taken ? undefined : (text) => setWhat({ ...what, text })}
          />
        ) : preview === undefined ? (
          <p className="soft">{problem === undefined && LOOK.asking}</p>
        ) : (
          <CommentsText
            parts={parts}
            leaveOut={
              count > 1 && !taken
                ? (id) => change(new Set([...leftOut, id]))
                : undefined
            }
          />
        )}
      </div>
      {leftOut.size > 0 && (
        <p className="send-left">
          {leftOutCount(leftOut.size)}{" "}
          {!taken && (
            <button
              type="button"
              className="drawer-link"
              onClick={() => change(NOBODY)}
            >
              {LOOK.putBack}
            </button>
          )}
        </p>
      )}
      <div id={says} className="send-says">
        {/* As it is now it can't go, so nothing is said of what happens when it does. */}
        {preview && isElsewhere && !isGone && !isCopied && (
          <p>{LOOK.elsewhere(who)}</p>
        )}
        {preview && !cannotGo && (
          <p>{isCopied ? SENT.copied : whatHappens(preview, who)}</p>
        )}
        {preview && preview.without_quote.length > 0 && (
          <p>{noQuotes(preview.without_quote.length)}</p>
        )}
        {preview && preview.keys.length > 0 && !isCopied && (
          <p className="send-keys">{keysIn(preview.keys, who)}</p>
        )}
        {wrong !== undefined && <Problem>{wrong}</Problem>}
      </div>
      <div ref={buttons} className="buttons">
        {preview && isByHand ? (
          <ByHand
            preview={preview}
            isReady={toCopy !== undefined}
            isCopied={isCopied}
            copy={() => void bringIt(preview)}
            failed={() => setRefused(LOOK.notCopied)}
            open={() => showTerminal(preview.run_id, close)}
          />
        ) : (
          <StartButton
            what={`${sizes} ${shown?.preview_id}`}
            off={shown === undefined || isTooLong || taken !== undefined}
            describedBy={says}
            press={() => void send()}
            tooEarly={() => announce(LOOK.early)}
          >
            {preview?.how === "waits" ? LOOK.sendLater : LOOK.send}
          </StartButton>
        )}
        <Button weight="quiet" onClick={close}>
          {isCopied ? LOOK.close : LOOK.cancel}
        </Button>
      </div>
    </dialog>
  );
}

/**
 * How often it has had another size. Then its button is in another place, and
 * without this it would look ready there although the first press doesn't count.
 */
function useSizes(ref: RefObject<HTMLElement | null>): number {
  const [sizes, setSizes] = useState(0);
  useEffect(() => {
    if (ref.current === null) return;
    const observer = new ResizeObserver(() => setSizes((so) => so + 1));
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, [ref]);
  return sizes;
}

function whatHappens(
  { how, reason, by_hand, begins }: ReviewPreview,
  who: string,
): string {
  if (how === "by_hand") return BY_HAND[by_hand ?? "conversation_unknown"](who);
  const stuck = reason === null ? undefined : STUCK[reason];
  const usual = (begins ? BEGINS[how] : undefined) ?? HOW[how];
  const words = (stuck ?? usual)(who);
  return how === "now" || how === "waits" ? `${words} ${TYPED}` : words;
}

/** One of several tools or conversations. */
function Choice({
  recipients,
  to,
  choose,
}: {
  recipients: readonly Recipient[];
  /** Undefined when the user has to choose one. */
  to: Recipient | undefined;
  choose: (it: Recipient) => void;
}) {
  const name = useId();
  const now = useTime();
  const labelOf = (it: Recipient) => {
    const who = whoIs(toolOf(it));
    if (it.kind === "new_run") return LOOK.anew(who);
    const title = titleOfRun(it.run);
    const when =
      it.run.live === null
        ? LOOK.goOn(momentOf(it.run.changed_at, now))
        : LOOK.runs(momentOf(it.run.created_at, now));
    return [who, title && LOOK.titled(title), when].filter(Boolean).join(", ");
  };
  return (
    <fieldset className="plain send-choice">
      <legend>{LOOK.to}</legend>
      {recipients.map((it) => (
        <label key={idOf(it)}>
          <input
            type="radio"
            name={name}
            checked={to !== undefined && idOf(it) === idOf(to)}
            onChange={() => choose(it)}
          />
          {labelOf(it)}
        </label>
      ))}
    </fieldset>
  );
}

/** When Goober can't take it there, the user can. */
function ByHand({
  preview,
  isReady,
  isCopied,
  copy,
  failed,
  open,
}: {
  preview: ReviewPreview;
  isReady: boolean;
  isCopied: boolean;
  /** Called once it is on the clipboard. */
  copy: () => void;
  /** Called when it isn't. */
  failed: () => void;
  /** Go to the terminal of the tool. */
  open: () => void;
}): ReactNode {
  const field = useRef<HTMLTextAreaElement>(null);
  if (isCopied)
    return (
      <Button weight="main" onClick={open}>
        {LOOK.open}
      </Button>
    );
  return (
    <>
      {/* It is copied from a field, as with Command and C. */}
      <textarea
        ref={field}
        className="unseen copy-field"
        readOnly
        tabIndex={-1}
        aria-hidden="true"
        value={preview.text}
      />
      <Button
        weight="main"
        busy={!isReady}
        onClick={() => {
          if (!copyField(field.current)) return failed();
          announce(SENT.copied);
          copy();
        }}
      >
        {LOOK.copy}
      </Button>
      {preview.run_id !== null && <Button onClick={open}>{LOOK.open}</Button>}
    </>
  );
}
