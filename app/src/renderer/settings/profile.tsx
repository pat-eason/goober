import { written } from "../identifiers/names.tsx";
import {
  purgeAbout,
  updateProfile,
  useProfile,
} from "../nav/data/workspace.ts";
import { DeleteText, OUT_OF_REACH } from "./parts/delete-text.tsx";
import { SavedText } from "./parts/saved.tsx";
import type { Section } from "./section.ts";

function Profile() {
  const { name, call_me, about } = useProfile();
  return (
    <>
      <div className="two">
        <SavedText
          data-setting-id="profile.name"
          label="Name"
          value={written(name)}
          save={(name) => updateProfile({ name })}
        />
        <SavedText
          data-setting-id="profile.call_me"
          label="What agents call you"
          value={written(call_me)}
          save={(call_me) => updateProfile({ call_me })}
        />
      </div>
      <div className="stack">
        <SavedText
          data-setting-id="profile.about"
          label="About you. Every agent reads this."
          lines={5}
          value={written(about)}
          note={
            about === "purged" ? (
              <span className="purged">
                What you wrote here was deleted for good.
              </span>
            ) : (
              "A session keeps the text that it started with."
            )
          }
          save={(about) => updateProfile({ about })}
        />
        <DeleteText
          label="Delete what you wrote about yourself"
          title="Delete what you wrote about yourself?"
          action="Delete it for good"
          purge={purgeAbout}
        >
          <p>
            The text goes, with every earlier version of it. Sessions that
            started with it go on without it.
          </p>
          <p>
            Your name, what agents call you and everything said in sessions
            stay.
          </p>
          <p className="soft">This can't be undone. {OUT_OF_REACH}</p>
        </DeleteText>
      </div>
    </>
  );
}

export const profile: Section = {
  id: "you",
  label: "You",
  title: "Your profile",
  lead: "How agents know you.",
  controls: [
    {
      id: "profile.name",
      label: "Name",
      kind: "text",
      synonyms: ["profile", "who I am"],
    },
    {
      id: "profile.call_me",
      label: "What agents call you",
      kind: "text",
      synonyms: ["nickname", "profile", "my name"],
    },
    {
      id: "profile.about",
      label: "About you",
      kind: "text",
      synonyms: ["profile", "bio", "instructions", "preferences"],
    },
  ],
  Component: Profile,
};
