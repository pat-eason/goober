import { setSiteAllowed, useSetting } from "../nav/data/workspace.ts";
import { announce } from "./parts/messages.ts";
import { About, Button, Problem, Row, useAction } from "./parts/parts.tsx";
import { UNCHANGED } from "./parts/saved.tsx";
import type { Section } from "./section.ts";

const SITES = {
  id: "links.allowed_sites",
  label: "Sites that open without a question",
} as const;

function Links() {
  const sites = useSetting(SITES.id) ?? [];
  return (
    <section
      className="section"
      aria-label={SITES.label}
      data-setting-id={SITES.id}
    >
      <h2>{SITES.label}</h2>
      {sites.length === 0 ? (
        <p className="soft">
          There are none. You can add one when you open a link to it.
        </p>
      ) : (
        <div className="rows">
          {sites.map((host) => (
            <Site key={host} host={host} />
          ))}
        </div>
      )}
    </section>
  );
}

function Site({ host }: { host: string }) {
  const { busy, problem, run } = useAction(UNCHANGED);
  return (
    <Row
      end={
        <Button
          weight="quiet"
          busy={busy}
          aria-label={`Remove ${host}`}
          onClick={async () => {
            if (await run(() => setSiteAllowed(host, false)))
              announce(`Links to ${host} ask again.`);
          }}
        >
          Remove
        </Button>
      }
    >
      <About name={host} />
      {problem !== undefined && <Problem>{problem}</Problem>}
    </Row>
  );
}

export const links: Section = {
  id: "links",
  label: "Links",
  title: "Links",
  lead: "A link that an agent wrote shows its address and asks before it opens in your browser.",
  controls: [
    {
      ...SITES,
      kind: "choice",
      synonyms: ["websites", "browser", "allowed", "trusted", "addresses"],
    },
  ],
  Component: Links,
};
