// How a file begins. Whoever has found one by its name sees here whether it is the
// right one. All of it is text, as in the tab of a file.

import { type CSSProperties, useEffect, useMemo, useState } from "react";
import { highlightRows, languageOfFile } from "../highlight/highlight.ts";
import "../highlight/highlight.css";
import { explain } from "../nav/data/problems.ts";
import { type Content, whole } from "./data/content.ts";
import { lineOf } from "./data/lines.ts";
import "./files.css";
import { EMPTY, moreLines, SAYINGS } from "./words.ts";

/** More than has room at once, and a moment to scroll. */
const LINES = 80;

type Begins =
  { of: string; content: Content } | { of: string; problem: unknown };

/** `folder` is the id of a workspace. */
export function Beginning({ folder, path }: { folder: string; path: string }) {
  const [begins, setBegins] = useState<Begins>();
  const of = `${folder}/${path}`;
  useEffect(() => {
    let isHere = true;
    const show = (now: Begins) => {
      if (isHere) setBegins(now);
    };
    // Nobody has agreed to see secrets by choosing a file in a list.
    whole({ ref: "", folder, path })().then(
      (content) => show({ of, content }),
      (problem) => show({ of, problem }),
    );
    return () => {
      isHere = false;
    };
  }, [of, folder, path]);
  // Between two files there is nothing rather than the wrong one.
  if (begins?.of !== of) return null;
  if ("problem" in begins)
    return <p className="note">{explain(begins.problem)}</p>;
  return <Lines content={begins.content} path={path} />;
}

export function Lines({
  content: { state, rows, of },
  path,
}: {
  content: Content;
  path: string;
}) {
  const first = useMemo(() => rows.slice(0, LINES), [rows]);
  const spans = useMemo(
    () => highlightRows(first, languageOfFile(path)),
    [first, path],
  );
  if (state !== "ok") {
    const { title, text } = SAYINGS[state];
    return (
      <p className="note">
        {title}. {text}
      </p>
    );
  }
  if (rows.length === 0) return <p className="note">{EMPTY.title}.</p>;
  const left = (of ?? rows.length) - first.length;
  return (
    <>
      <div
        className="file-begins code"
        style={
          { "--view-digits": String(first.length).length } as CSSProperties
        }
      >
        {first.map(({ number, text }, at) => (
          <div key={number} className="file-begins-line">
            <span className="view-number" aria-hidden="true">
              {number}
            </span>
            <span className="view-text">
              {lineOf(text, spans[at])[0].map(({ text, kind }, at) =>
                kind === undefined ? (
                  text
                ) : (
                  // biome-ignore lint/suspicious/noArrayIndexKey: a place in the line.
                  <span key={at} className={`code-${kind}`}>
                    {text}
                  </span>
                ),
              )}
            </span>
          </div>
        ))}
      </div>
      {left > 0 && <p className="note">{moreLines(left)}</p>}
    </>
  );
}
