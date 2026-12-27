// How many lines were added and removed. The signs say which is which, so nobody
// needs the colours.

import "./lines.css";

export function Lines({
  added,
  removed,
  title,
}: {
  added: number;
  removed: number;
  title?: string | undefined;
}) {
  return (
    <span className="lines code" title={title}>
      {added > 0 && (
        <span className="lines-added">+{added.toLocaleString("en")}</span>
      )}
      {removed > 0 && (
        <span className="lines-removed">−{removed.toLocaleString("en")}</span>
      )}
    </span>
  );
}
