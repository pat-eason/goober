// What somebody wrote, as elements. Text only ever becomes a child of one of the
// elements below, so it cannot become markup, and nothing here has an address
// that is loaded. All of it can come from somebody who wants to mislead.

import {
  createContext,
  Fragment,
  memo,
  type ReactNode,
  useContext,
  useEffect,
  useRef,
  useState,
} from "react";
import { findPaths, type PrintedPath } from "../../files/paths.ts";
import {
  type Language,
  languageOf,
  pieces,
  type Span,
} from "../../highlight/highlight.ts";
import { Painter } from "../../highlight/painter.ts";
import { CopyButton } from "../../settings/parts/copy.tsx";
import { parts } from "../../shell/hidden.ts";
import { type Code, copiedCode } from "./copied.ts";
import { type Inline, type Link, textOf } from "./inline.ts";
import { Address } from "./link.tsx";
import type { Block, Cell } from "./markdown.ts";

/** Handles that are a mention here, in small letters. The others are text. */
export const Members = createContext<ReadonlySet<string>>(new Set());

/**
 * Whether something in it can be pressed: a link that is followed, code that is
 * copied. Where it can't, a link says where it leads.
 */
export const Links = createContext(true);

/** Finds the file that somebody has named, if there is one that can be opened. */
export type FindNamed = (
  named: Pick<PrintedPath, "path" | "line">,
) => Promise<NamedFile | undefined>;

export interface NamedFile {
  /** All of its path. Less than that can have been written. */
  path: string;
  open: () => void;
}

/** Undefined where no file can be opened. */
export const Files = createContext<FindNamed | undefined>(undefined);

/** A text with its hidden characters shown as what they are. */
export const Plain = ({ children }: { children: string }): ReactNode => {
  const all = parts(children);
  if (all.length === 1 && typeof all[0] === "string") return all[0];
  return all.map((part, at) =>
    typeof part === "string" ? (
      part
    ) : (
      // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
      <HiddenCharacter key={at} name={part.hidden} />
    ),
  );
};

const BETWEEN_BACKTICKS = /`([^`\n]+)`/;

/**
 * The same with what is between backticks as the code that it is, and nothing else:
 * agents write like that in tasks and questions too. Never for what a coding tool
 * would run, where a backtick means something.
 */
export function Coded({
  children,
  files = false,
}: {
  children: string;
  /** A file that is named in it can be opened. Never inside of a button. */
  files?: boolean;
}): ReactNode {
  return children.split(BETWEEN_BACKTICKS).map((piece, at) => {
    if (at % 2 === 0)
      // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
      return <Plain key={at}>{piece}</Plain>;
    const code = (
      <code className="code coded">
        <Plain>{piece}</Plain>
      </code>
    );
    // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
    if (!files) return <Fragment key={at}>{code}</Fragment>;
    return (
      // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
      <MaybeFile key={at} name={piece}>
        {code}
      </MaybeFile>
    );
  });
}

const HiddenCharacter = ({ name }: { name: string }) => (
  <span
    className="hidden-character"
    title="A character that can't be seen, or that reorders text"
  >
    {name}
  </span>
);

/** A word that a text begins with, and what is shown in its place. */
export interface First {
  word: string;
  shown: ReactNode;
}

/** What comes after that word in its line. Undefined where that begins otherwise. */
function afterWord(
  block: Block | undefined,
  word: string,
): readonly Inline[] | undefined {
  if (block?.kind !== "paragraph") return undefined;
  const [said, ...others] = block.inside;
  return typeof said === "string" && said.startsWith(word)
    ? [said.slice(word.length), ...others]
    : undefined;
}

/** A whole text. What has not changed since the last time is not drawn again. */
export function Text({
  blocks,
  first,
}: {
  blocks: readonly Block[];
  first?: First | undefined;
}) {
  const after = first && afterWord(blocks[0], first.word);
  return (
    <div className="text">
      {first && (
        <p dir="auto">
          {first.shown}
          {after && <Line of={after} />}
        </p>
      )}
      <Blocks of={after ? blocks.slice(1) : blocks} />
    </div>
  );
}

const Blocks = ({ of }: { of: readonly Block[] }) =>
  of.map((block, at) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: a text only grows at its end.
    <BlockView key={at} block={block} />
  ));

const BlockView = memo(function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case "paragraph":
      return (
        <p dir="auto">
          <Line of={block.inside} />
        </p>
      );
    case "heading": {
      // A message has a heading of its own, and these are below it.
      const level = Math.min(6, block.level + 2);
      const Heading = `h${level}` as "h3";
      return (
        <Heading data-level={block.level} dir="auto">
          <Line of={block.inside} />
        </Heading>
      );
    }
    case "rule":
      return <hr />;
    case "code":
      return (
        <figure className="code-block">
          <CopyCode code={block} />
          {block.language !== "" && (
            <figcaption>
              <Plain>{block.language}</Plain>
            </figcaption>
          )}
          <pre className="code">
            <code>
              <Pieces of={block} language={languageOf(block.language)} />
            </code>
          </pre>
        </figure>
      );
    case "quote":
      return (
        <blockquote>
          <Blocks of={block.inside} />
        </blockquote>
      );
    case "list": {
      const items = block.items.map(({ ticked, inside }, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: as above.
        <li key={at} dir="auto" data-ticked={ticked}>
          {ticked !== undefined && (
            <span
              className="tick"
              role="img"
              aria-label={ticked ? "Done" : "Not done"}
            >
              {ticked ? "\u{2713}" : ""}
            </span>
          )}
          <Blocks of={inside} />
        </li>
      ));
      return block.start === undefined ? (
        <ul>{items}</ul>
      ) : (
        <ol start={block.start}>{items}</ol>
      );
    }
    case "table":
      return <Table block={block} />;
  }
});

function CopyCode({ code }: { code: Code }) {
  if (!useContext(Links)) return null;
  return (
    <div className="code-actions">
      <CopyButton
        label="Copy this code"
        word="Copy"
        what={() => copiedCode(code)}
      />
    </div>
  );
}

/** What was drawn stays as it is while the code still grows at its end. */
function Pieces({
  of,
  language,
}: {
  of: Code;
  language: Language | undefined;
}) {
  const [painter] = useState(() => new Painter());
  const spans = painter.paint(of.pieces, language);
  return of.pieces.map((piece, at) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: as above.
    <Piece key={at} text={piece} spans={spans[at]} />
  ));
}

const Piece = memo(function Piece({
  text,
  spans,
}: {
  text: string;
  spans: readonly Span[] | undefined;
}) {
  if (!spans?.length) return <Plain>{text}</Plain>;
  return pieces(text, spans).map(({ text, kind, isHidden }, at) => {
    // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
    if (isHidden) return <HiddenCharacter key={at} name={text} />;
    if (kind === undefined) return text;
    return (
      // biome-ignore lint/suspicious/noArrayIndexKey: as above.
      <span key={at} className={`code-${kind}`}>
        {text}
      </span>
    );
  });
});

function Table({ block }: { block: Extract<Block, { kind: "table" }> }) {
  const { align, head, rows } = block;
  const cells = (row: readonly Cell[], Kind: "th" | "td") =>
    row.map((cell, at) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: a column.
      <Kind key={at} data-align={align[at]} dir="auto">
        <Line of={cell} />
      </Kind>
    ));
  return (
    // It can be wider than the message, and then it has to be moved by keys too.
    // biome-ignore lint/a11y/noNoninteractiveTabindex: a part that scrolls.
    <section className="table" aria-label="Table" tabIndex={0}>
      <table>
        <thead>
          <tr>{cells(head, "th")}</tr>
        </thead>
        <tbody>
          {rows.map((row, at) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: as above.
            <tr key={at}>{cells(row, "td")}</tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

const Line = ({ of }: { of: readonly Inline[] }) =>
  of.map((each, at) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: as above.
    <Piecewise key={at} of={each} />
  ));

function Piecewise({ of }: { of: Inline }): ReactNode {
  if (typeof of === "string") return <Plain>{of}</Plain>;
  switch (of.kind) {
    case "break":
      return <br />;
    case "code":
      return <CodeView text={of.text} />;
    case "mention":
      return <Mention name={of.name} />;
    case "link":
    case "picture":
      return <LinkView link={of} />;
    case "strong":
    case "em":
    case "del": {
      const Kind = of.kind;
      return (
        <Kind>
          <Line of={of.inside} />
        </Kind>
      );
    }
  }
}

/** What an agent puts between backticks. A file of the project can be opened. */
const CodeView = ({ text }: { text: string }) => (
  <MaybeFile name={text}>
    <code className="code">
      <Plain>{text}</Plain>
    </code>
  </MaybeFile>
);

function MaybeFile({ name, children }: { name: string; children: ReactNode }) {
  const find = useContext(Files);
  const [named, more] = findPaths(name);
  // All of it, so that what is pressed is what opens.
  const isPath = more === undefined && named?.length === name.length;
  if (find === undefined || !isPath) return children;
  return (
    <FileName path={named.path} line={named.line} find={find}>
      {children}
    </FileName>
  );
}

/**
 * It is looked for when it comes into sight, and again each time: a file can be
 * written after somebody has named it.
 */
export function FileName({
  path,
  line,
  find,
  children,
}: {
  path: string;
  line: number | undefined;
  find: FindNamed;
  children: ReactNode;
}) {
  const place = useRef<HTMLSpanElement>(null);
  const [file, setFile] = useState<NamedFile>();
  useEffect(() => {
    let wanted = true;
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some(({ isIntersecting }) => isIntersecting)) return;
      find({ path, line }).then(
        (file) => wanted && setFile(file),
        () => {},
      );
    });
    if (place.current) seen.observe(place.current);
    return () => {
      wanted = false;
      seen.disconnect();
    };
  }, [find, path, line]);
  return (
    <span className="named-file" ref={place}>
      {file ? (
        <button type="button" title={`Open ${file.path}`} onClick={file.open}>
          {children}
        </button>
      ) : (
        children
      )}
    </span>
  );
}

function Mention({ name }: { name: string }) {
  const members = useContext(Members);
  // Dashes at the end belong to the sentence, unless the handle has them.
  const handle = [name, name.replace(/[-_]+$/, "")].find((each) =>
    members.has(each.toLowerCase()),
  );
  if (handle === undefined) return `@${name}`;
  return (
    <>
      <span className="mention">@{handle}</span>
      {name.slice(handle.length)}
    </>
  );
}

/**
 * The words and where they lead, both. Words that look like an address say
 * nothing about the real one.
 */
function LinkView({ link }: { link: Link }) {
  const { kind, address, href, inside } = link;
  const canFollow = useContext(Links);
  const same = inside.length === 0 || textOf(inside) === href;
  const words = same ? undefined : <Line of={inside} />;
  const picture = kind === "picture" ? "Picture, not loaded: " : "";
  if (href === undefined || !canFollow)
    return (
      <span className="no-link">
        {picture}
        {words} {words && "("}
        <span className="address">
          <Plain>{address}</Plain>
        </span>
        {words && ")"}
      </span>
    );
  return (
    <>
      {picture}
      <Address href={href}>{words}</Address>
    </>
  );
}
