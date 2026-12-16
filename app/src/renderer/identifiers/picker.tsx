import { COLORS, type Color, ICONS, type Icon } from "@goober/protocol";
import { type ReactNode, useId } from "react";
import { COLOR_NAMES, ICON_NAMES } from "./glyphs.ts";
import { Glyph, tint } from "./marks.tsx";

/**
 * Choose a colour and an icon. Each is a set of radio buttons, so Tab stops
 * once and the arrows move. `children` is how it looks.
 */
export function IdentityPicker({
  color,
  icon,
  choose,
  children,
}: {
  color: Color;
  icon: Icon;
  choose: (look: { color?: Color; icon?: Icon }) => void;
  children: ReactNode;
}) {
  return (
    <div className="identity">
      <div className="identity-choices" style={tint(color)}>
        <Choices label="Colour" chosen={COLOR_NAMES[color]} className="colors">
          {(name) =>
            COLORS.map((each) => (
              <label key={each} className="swatch" title={COLOR_NAMES[each]}>
                <input
                  type="radio"
                  name={name}
                  aria-label={COLOR_NAMES[each]}
                  checked={each === color}
                  onChange={() => choose({ color: each })}
                />
                <span className="swatch-dot" style={tint(each)} />
              </label>
            ))
          }
        </Choices>
        <Choices label="Icon" chosen={ICON_NAMES[icon]} className="icons">
          {(name) =>
            ICONS.map((each) => (
              <label
                key={each}
                className="icon-choice"
                title={ICON_NAMES[each]}
              >
                <input
                  type="radio"
                  name={name}
                  aria-label={ICON_NAMES[each]}
                  checked={each === icon}
                  onChange={() => choose({ icon: each })}
                />
                <Glyph icon={each} />
              </label>
            ))
          }
        </Choices>
      </div>
      <div className="identity-preview">
        <p className="label">How it looks</p>
        {children}
      </div>
    </div>
  );
}

function Choices({
  label,
  chosen,
  className,
  children,
}: {
  label: string;
  /** In words too, because not everybody can tell the colours apart. */
  chosen: string;
  className: string;
  children: (name: string) => ReactNode;
}) {
  const name = useId();
  return (
    <fieldset className={className}>
      <legend>
        {label} <span className="chosen">{chosen}</span>
      </legend>
      <div className="set">{children(name)}</div>
    </fieldset>
  );
}
