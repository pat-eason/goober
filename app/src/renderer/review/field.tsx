// Where somebody writes about lines, right below them. It keeps nothing itself:
// see data/pad.ts.

import { REVIEW_LIMITS } from "@goober/protocol";
import { useEffect, useLayoutEffect, useRef } from "react";
import { explain } from "../nav/data/problems.ts";
import { Button, Problem } from "../settings/parts/parts.tsx";
import type { Writing } from "./data/pad.ts";
import { pad } from "./data/reviews.ts";
import { commentOn, FIELD, NO_QUOTE, tooLong } from "./words.ts";

export function CommentField({
  writing: { key, place, quote, text, times, stored, problem },
  back,
}: {
  writing: Writing;
  /** Give the keyboard back to where it was. */
  back: () => void;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: each time that the user goes to it.
  useLayoutEffect(() => {
    const it = field.current;
    if (!it || !pad.takesKeys(key)) return;
    // The text moves by itself to where all of this is seen.
    it.focus({ preventScroll: true });
    it.setSelectionRange(it.value.length, it.value.length);
  }, [key, times]);
  useEffect(() => pad.hold(key), [key]);
  const label = commentOn(place);
  const isTooLong = text.length > REVIEW_LIMITS.body;
  const finish = () => {
    if (isTooLong) return;
    void pad.close(key);
    back();
  };
  return (
    <section className="comment comment-open" aria-label={label}>
      <textarea
        ref={field}
        aria-label={label}
        aria-invalid={isTooLong || undefined}
        placeholder={`${label}…`}
        rows={2}
        value={text}
        onChange={({ target }) => pad.type(key, target.value)}
        onBlur={() => void pad.keep(key)}
        onKeyDown={(event) => {
          // The first Return can be for the word that is being put together.
          if (event.nativeEvent.isComposing) return;
          const isDone = event.key === "Enter" && event.metaKey;
          if (event.key !== "Escape" && !(isDone && !event.shiftKey)) return;
          event.preventDefault();
          event.stopPropagation();
          finish();
        }}
      />
      {isTooLong ? (
        <Problem>{tooLong(text.length)}</Problem>
      ) : (
        problem !== undefined && (
          <Problem>
            {FIELD.notKept} {explain(problem)}
          </Problem>
        )
      )}
      {quote === null && <p className="comment-note">{NO_QUOTE}</p>}
      <div className="comment-foot">
        <Button onClick={finish}>
          {stored === undefined ? FIELD.add : FIELD.save}
          <span className="view-key" aria-hidden="true">
            ⌘↩
          </span>
        </Button>
        <Button
          weight="quiet"
          onClick={() => {
            void pad.remove(key);
            back();
          }}
        >
          {FIELD.delete}
        </Button>
        <span className="comment-note">{FIELD.draft}</span>
      </div>
    </section>
  );
}
