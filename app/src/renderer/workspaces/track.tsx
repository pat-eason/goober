import { marked } from "../identifiers/names.tsx";

/**
 * A branch that leaves the one it was made from. Dotted and grey when its
 * folder isn't there. The names say the same in words.
 */
export function BranchTrack({
  from,
  branch,
  gone = false,
}: {
  /** Nothing when nobody knows any more. */
  from?: string | undefined;
  branch: string;
  gone?: boolean;
}) {
  return (
    <div className="branch-track" data-gone={gone || undefined}>
      {from !== undefined && (
        <bdi className="path track-from">{marked(from)}</bdi>
      )}
      <svg viewBox="0 0 320 74" preserveAspectRatio="none" aria-hidden="true">
        <path className="track-main" d="M0 8 H320" />
        <path className="track-branch" d="M70 8 C110 8 104 66 146 66 H320" />
      </svg>
      <bdi className="path track-branch-name">{marked(branch)}</bdi>
    </div>
  );
}
