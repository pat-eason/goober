// The part of the settings about repositories and the folders made from them.

import { SETTINGS } from "@goober/protocol";
import { useState } from "react";
import {
  FolderPath,
  marked,
  Name,
  plainName,
  written,
} from "../identifiers/names.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import { Refusal } from "../nav/data/problems.ts";
import { setSetting, useSetting } from "../nav/data/workspace.ts";
import { FolderIcon } from "../nav/icons.tsx";
import { Confirm } from "../settings/parts/confirm.tsx";
import { announce, toast } from "../settings/parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Problem,
  Row,
  Section,
  useAction,
  useSaving,
} from "../settings/parts/parts.tsx";
import { SavedText, UNCHANGED } from "../settings/parts/saved.tsx";
import type { Section as SettingsSection } from "../settings/section.ts";
import { addressOf, go } from "../shell/routes.ts";
import { AddRepository } from "./add-repository.tsx";
import { BaseField, useRefs } from "./base-field.tsx";
import {
  type RepositoryEntry,
  readRoot,
  removeRepository,
  setRoot,
  updateRepository,
  useRepositories,
  useRepositoriesKnown,
} from "./data.ts";
import { forgetBase, forgetHabit } from "./habits.ts";
import { SetupEditor } from "./setup-editor.tsx";
import "./workspaces.css";

const ID = "workspaces";
const REPOSITORY = "repository";

/** Where one repository is changed. */
export const repositoryAddress = (id: string): string =>
  addressOf("settings", ID, REPOSITORY, id);

function Workspaces({ rest: [part, id = ""] }: { rest: readonly string[] }) {
  const repositories = useRepositories();
  const known = useRepositoriesKnown();
  if (part === REPOSITORY) {
    const repository = repositories.get(id);
    if (repository && !repository.removed)
      return <OneRepository key={id} repository={repository} />;
    return (
      <>
        <p className="soft">
          {known
            ? "This repository isn't in Goober any more."
            : "Getting the repositories."}
        </p>
        <Back />
      </>
    );
  }
  return (
    <>
      <Root />
      <Minutes />
      <Repositories
        all={[...repositories.values()].filter(({ removed }) => !removed)}
        known={known}
      />
    </>
  );
}

const Back = () => (
  <div className="buttons">
    <ButtonLink weight="quiet" href={addressOf("settings", ID)}>
      All repositories
    </ButtonLink>
  </div>
);

/** It is changed with the dialog of the system, so nothing is mistyped. */
function Root() {
  const { answer, again } = useAnswer(readRoot);
  const { busy, problem, run } = useAction(UNCHANGED);
  const change = (path: () => Promise<string | null | undefined>) =>
    run(async () => {
      const chosen = await path();
      if (chosen === null) return;
      await setRoot(chosen);
      again();
      announce("New workspaces go there from now on.");
    });
  return (
    <div className="stack" data-setting-id="workspaces_root">
      <Row
        end={
          <>
            <Button
              busy={busy}
              onClick={() => void change(() => window.goober.chooseFolder())}
            >
              <FolderIcon />
              Choose another
            </Button>
            {answer.state === "answered" && answer.value.chosen && (
              <Button
                weight="quiet"
                busy={busy}
                onClick={() => void change(async () => undefined)}
              >
                Use the usual one
              </Button>
            )}
          </>
        }
      >
        <About
          name="Keep new workspaces in"
          note={
            <>
              {answer.state === "answered" && (
                <>
                  <FolderPath of={{ text: answer.value.path }} />
                  <br />
                </>
              )}
              Workspaces you already have stay where they are. The path can't
              have spaces in it.
            </>
          }
        />
        {answer.state === "failed" && <Problem>{answer.problem}</Problem>}
        {problem !== undefined && <Problem>{problem}</Problem>}
      </Row>
    </div>
  );
}

const { min, max } = SETTINGS["workspaces.setup_minutes"];

function Minutes() {
  const minutes = useSetting("workspaces.setup_minutes");
  return (
    <SavedText
      data-setting-id="workspaces.setup_minutes"
      label="Stop a setup after this many minutes"
      note="For a command that never ends. The workspace stays, and you can try again."
      aside
      inputMode="numeric"
      value={minutes === undefined ? "" : String(minutes)}
      save={async (text) => {
        if (!/^\s*\d{1,5}\s*$/.test(text))
          throw new Refusal(`Enter a whole number from ${min} to ${max}.`);
        await setSetting("workspaces.setup_minutes", Number(text));
      }}
    />
  );
}

function Repositories({
  all,
  known,
}: {
  all: readonly RepositoryEntry[];
  known: boolean;
}) {
  return (
    <Section
      title="Repositories"
      note="Goober makes separate copies from these. Your own checkout stays as it is."
    >
      {known && all.length === 0 && <p className="soft">There are none yet.</p>}
      <div>
        {all.map(({ id, name, main_path, has_setup }) => (
          <Row
            key={id}
            end={
              <ButtonLink
                href={repositoryAddress(id)}
                aria-label={`Edit ${plainName(name)}`}
              >
                Edit
              </ButtonLink>
            }
          >
            <About
              name={<Name of={name} />}
              note={
                <>
                  <FolderPath of={main_path} />
                  <br />
                  {has_setup ? "Has a setup command" : "No setup command"}
                </>
              }
            />
          </Row>
        ))}
      </div>
      <AddRepository done={(id) => go("settings", ID, REPOSITORY, id)} />
    </Section>
  );
}

function OneRepository({ repository }: { repository: RepositoryEntry }) {
  const { id, name, main_path } = repository;
  return (
    <>
      <Back />
      <Section title={plainName(name)} note={<FolderPath of={main_path} />}>
        <div className="two">
          <SavedText
            label="Name"
            note="New workspaces go into a folder with this name."
            value={written(name)}
            save={(name) => updateRepository({ id, name })}
          />
          <Base repository={repository} />
        </div>
      </Section>
      <Section
        title="Workspace setup"
        note="For every project from this repository. A change counts the next time a setup runs."
      >
        <SetupEditor id={id} />
      </Section>
      <Remove repository={repository} />
    </>
  );
}

function Base({
  repository: { id, default_base_ref },
}: {
  repository: RepositoryEntry;
}) {
  const { answer } = useRefs(id);
  const stored = written(default_base_ref);
  const [typed, setTyped] = useState<string>();
  const { problem, run } = useSaving(UNCHANGED);
  const names = answer.state === "answered" ? answer.value?.names : undefined;
  const save = async (base: string) => {
    if (await run(() => updateRepository({ id, default_base_ref: base }))) {
      setTyped(undefined);
      // Said here, it counts more than what was chosen for the last project.
      forgetBase(id);
    }
  };
  const current = answer.state === "answered" && answer.value?.current;
  return (
    <div className="code-field">
      <BaseField
        label="New projects start from"
        none={
          current
            ? `What is checked out, now ${marked(current.replace(/^refs\/heads\//, ""))}`
            : "What is checked out"
        }
        refs={answer}
        value={typed ?? stored}
        problem={problem}
        onChoose={(base) => {
          setTyped(base);
          // One that is typed is saved once it is all there.
          if (base === "" || names?.includes(base)) void save(base);
        }}
      />
      {typed !== undefined && typed !== "" && !names?.includes(typed) && (
        <div className="buttons">
          <Button onClick={() => void save(typed)}>Save</Button>
        </div>
      )}
    </div>
  );
}

function Remove({ repository: { id, name } }: { repository: RepositoryEntry }) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Row end={<Button onClick={() => setAsking(true)}>Remove</Button>}>
        <About
          name="Take this repository out of Goober"
          note="Nothing in its folder changes. Workspaces made from it stay."
        />
      </Row>
      {asking && (
        <Confirm
          title={`Take ${plainName(name)} out of Goober?`}
          action="Remove"
          close={() => setAsking(false)}
          run={async () => {
            const { finished } = await removeRepository(id);
            // What the last project from it was like is no use any more. If
            // this fails, the repository is still out.
            await forgetHabit(id).catch(() => {});
            toast({
              text: finished
                ? "The repository is out of Goober. Its folder is as it was."
                : "The repository is out of Goober. Its texts aren't deleted everywhere yet, and Goober keeps trying.",
            });
            go("settings", ID);
          }}
        >
          <p>
            What goes: its name and path in Goober, its setup command and the
            list of files to copy, for good.
          </p>
          <p>
            What stays: the repository on your Mac with every branch, and the
            workspaces that were made from it. Their setup can't run again, and
            Goober can't move them to the Trash any more.
          </p>
        </Confirm>
      )}
    </>
  );
}

export const workspaces: SettingsSection = {
  id: ID,
  label: "Workspaces",
  title: "Workspaces",
  lead: "Where project copies live, and how each repository is set up.",
  controls: [
    {
      id: "workspaces_root",
      label: "Keep new workspaces in",
      kind: "text",
      synonyms: ["folder", "worktree", "location", "repository", "path"],
    },
    {
      id: "workspaces.setup_minutes",
      label: "Stop a setup after this many minutes",
      kind: "number",
      synonyms: ["timeout", "install", "setup command", "time limit"],
    },
  ],
  Component: Workspaces,
};
