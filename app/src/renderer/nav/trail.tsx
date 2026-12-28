import { Fragment, type ReactNode } from "react";
import { Slot } from "../shell/slots.tsx";

/** Where the user is, in the top bar. The last part is this screen. */
export function Trail({
  parts,
}: {
  parts: readonly { name: ReactNode; href?: string }[];
}) {
  return (
    <Slot name="crumbs">
      <nav className="trail" aria-label="Where you are">
        {parts.map(({ name, href }, at) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: a place in the trail.
          <Fragment key={at}>
            {at > 0 && (
              <span className="between" aria-hidden="true">
                /
              </span>
            )}
            {href === undefined ? (
              <span aria-current={at === parts.length - 1 ? "page" : undefined}>
                {name}
              </span>
            ) : (
              // The last one is where the user is, and leads to more about it.
              <a
                href={href}
                aria-current={at === parts.length - 1 ? "location" : undefined}
              >
                {name}
              </a>
            )}
          </Fragment>
        ))}
      </nav>
    </Slot>
  );
}
