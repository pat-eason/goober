// A key, below its row: whose it is, and the field for it.

import { useState } from "react";
import { KeyForm } from "../settings/key-form.tsx";
import { Choice } from "../settings/parts/parts.tsx";
import { type Company, companyOptions } from "../settings/providers.ts";

export function KeyPanel({
  saved,
  close,
}: {
  saved: () => void;
  close: () => void;
}) {
  const [company, setCompany] = useState<Company>("anthropic");
  return (
    <>
      <Choice
        label="From"
        value={company}
        options={companyOptions}
        onChoose={setCompany}
      />
      <KeyForm
        key={company}
        provider={company}
        saved={saved}
        cancel={close}
        atOnce
      />
      <p className="note">
        A key that you paste is saved at once. It goes into the Mac Keychain.
        Goober can use it, and can't show it to you again.
      </p>
    </>
  );
}
