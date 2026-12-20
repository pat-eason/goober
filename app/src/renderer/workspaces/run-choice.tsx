import type { Setup } from "@goober/protocol";
import { useId } from "react";

/**
 * Whether the setup command runs this time. It stands right by the command and
 * the branch it would run on, so nobody agrees to something they can't see.
 */
export function RunChoice({
  value,
  onChoose,
}: {
  value: Setup;
  onChoose: (setup: Setup) => void;
}) {
  const name = useId();
  return (
    <fieldset className="run-choice">
      <legend className="unseen">Setup command</legend>
      {(
        [
          ["run", "Run"],
          ["skip", "Skip"],
        ] as const
      ).map(([setup, label]) => (
        <label key={setup}>
          <input
            type="radio"
            name={name}
            checked={value === setup}
            onChange={() => onChoose(setup)}
          />
          {label}
        </label>
      ))}
    </fieldset>
  );
}
