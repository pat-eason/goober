// What went wrong, in words for the person who just did something. The engine's
// own messages are for whoever writes a client.

import { EngineError } from "../../shell/engine.ts";

const KEYCHAIN =
  "The Mac Keychain didn't let Goober in. Unlock it, or allow Goober when macOS asks, and try again.";

/** By the codes of docs/PROTOCOL.md and those that the app adds. */
const SENTENCES: Record<string, string> = {
  // The connection.
  not_connected:
    "Goober isn't connected to its engine right now. Try again in a moment.",
  connection_lost:
    "The connection was lost before the engine answered, so this may or may not have worked. Look before you try again.",
  too_many_requests: "Goober is busy with too much at once. Try again.",
  bad_request: "Goober couldn't send this to its engine.",
  bad_params: "Goober's engine didn't understand this request.",
  unknown_method: "Goober's engine can't do this.",
  response_too_large: "The engine's answer was too large to show.",
  internal:
    "Something went wrong in Goober's engine, and nothing was changed. Try again.",

  // Things that are gone.
  agent_not_found: "This agent isn't there any more.",
  channel_not_found: "This channel isn't there any more.",
  project_not_found: "This project isn't there any more.",
  session_not_found: "This session isn't there any more.",

  // Names and texts.
  name_empty: "It needs a name.",
  name_characters:
    "It can't have line breaks, or characters that hide or reorder text.",
  text_too_long: "It's too long.",
  handle_invalid:
    "Start with a letter. Use 2 to 32 lowercase letters, numbers, - or _.",
  handle_reserved: "Goober speaks under this handle itself. Pick another.",
  handle_taken: "Another agent already uses this handle. Pick another.",
  provider_unknown: "Goober doesn't know this provider.",
  model_invalid:
    "Enter the provider's own id of the model, without spaces. An API key doesn't belong here.",
  identifier_unknown: "Goober doesn't know this colour or icon.",
  coding_tool_unknown: "Goober doesn't know this coding tool.",

  // Agents of a channel or session.
  too_many_agents: "That's more agents than can take part.",
  agent_twice: "One of the agents is in the list twice.",
  agent_archived: "One of the agents is archived. Bring it back first.",
  agents_required:
    "Nobody would answer there. Add an agent to the channel first.",
  lead_not_in_agents: "Whoever answers by default has to be in the channel.",

  // States.
  channel_archived: "This channel is archived. Bring it back first.",
  project_closed: "This project is closed. Open it again first.",
  project_open: "Close the project first.",
  project_purged:
    "It can't be opened again, because where its files are was deleted.",
  workspace_forgotten:
    "It can't be opened again, because Goober gave up its folder. Make a new project for the folder.",
  workspace_kind_unavailable: "Goober can't make separate copies yet.",

  // Folders.
  folder_not_absolute: "Choose the folder again. This isn't a full path.",
  folder_not_found: "There is no folder there.",
  folder_not_a_folder: "That's a file. Choose a folder.",
  folder_link_loop: "The links in this path lead in a circle.",
  folder_not_readable:
    "Goober can't open this folder. macOS may have to allow it first, in System Settings, Privacy & Security.",
  folder_characters:
    "The path of this folder has line breaks or control characters in it. Rename the folder first.",
  folder_path_too_long: "The path of this folder is longer than macOS allows.",
  folder_in_workspace:
    "Another project uses this folder, or one around it. That project may be closed. Choose another folder.",
  folder_contains_workspace:
    "Another project uses a folder inside this one. That project may be closed. Choose another folder.",
  folder_in_workspaces_root:
    "Goober keeps its own copies there. Choose another folder.",
  folder_contains_workspaces_root:
    "The place where Goober keeps its own copies is inside this folder. Choose another one.",
  folder_reserved:
    "A project can't use your whole home folder, the system's folders or Goober's own. Choose a folder inside your home folder.",
  folder_changed:
    "The folder was moved or replaced. Put it back where it was, or choose it again.",

  // Keys.
  key_invalid:
    "That doesn't look like a key. A key has no spaces or line breaks in it.",
  no_key: "There is no key for this provider yet.",
  keychain_denied: KEYCHAIN,
  keychain: KEYCHAIN,
  secret_store_failed: KEYCHAIN,
  secret_not_text:
    "What the Keychain has under this name isn't a key. Add the key again.",

  // Money.
  limits_not_set: "Choose both spending limits first. Either can be off.",
  amount_too_large: "That's too much. The most is a million dollars.",
  price_unknown:
    "Goober doesn't know what this model costs, and can't keep to your limits without that.",
  daily_stop:
    "This could pass your limit for today, so nothing was sent. Raise the limit or try again tomorrow.",
  ask_to_continue:
    "This could cost more than the amount you want to be asked about, so nothing was sent.",

  // Settings.
  setting_unknown: "Goober's engine doesn't know this setting.",
  setting_wrong_type: "This setting can't be that.",
  setting_out_of_range: "This is outside of what is possible here.",
  setting_user_only: "This setting is changed in a place of its own.",
  setting_elsewhere: "This setting is changed in a place of its own.",
  setting_change_not_found: "There is nothing to undo any more.",
  setting_changed_since:
    "It was changed again since then, so it stays as it is.",
  setting_not_undoable: "This can't be undone.",
  setting_text_purged:
    "What was there before has been deleted, so it can't come back.",
  setting_not_text: "There is no text in this setting to delete.",
  host_invalid: "That isn't the name of a website.",

  // What a provider said to a test.
  auth: "The provider refused this key. Replace it, or check the key on the provider's website.",
  billing:
    "The provider wants to be paid first. Look at the billing page on its website.",
  rate_limited:
    "The provider wants fewer requests for now. Try again in a while.",
  overloaded: "The provider is overloaded. Try again in a while.",
  model_not_found:
    "The provider doesn't know this model, or your key can't use it.",
  rejected: "The provider didn't accept the request.",
  provider_failed: "Something went wrong at the provider. Try again later.",
  redirected:
    "The provider's address led somewhere else, and Goober doesn't follow.",
  unreachable: "Goober couldn't reach the provider. Are you online?",
  interrupted: "The connection to the provider broke off. Try again.",
  timed_out: "The provider took too long to answer. Try again.",
  bad_response: "The provider's answer made no sense to Goober.",
  bad_key: "The key has characters in it that can't be sent. Replace it.",
  context_full: "The provider says the request is too long for this model.",
  provider_unavailable: "Goober couldn't set up a connection to the provider.",

  // Why a deletion isn't finished.
  database_in_use: "something is still reading Goober's files",
  backup_not_deleted: "a backup that Goober made can't be deleted",
  database_write_failed: "Goober can't write to its files",
};

const known = (code: string): string | undefined =>
  Object.hasOwn(SENTENCES, code) ? SENTENCES[code] : undefined;

/** Something that the app says in words of its own. `message` is for the user. */
export class Refusal extends Error {
  /** The name that the engine has for what is wrong, as in its parameters. */
  readonly field: string | undefined;

  constructor(message: string, field?: string) {
    super(message);
    this.field = field;
  }
}

/** Which of several fields an error is about. The engine says it first. */
export function fieldOf(error: unknown): string | undefined {
  if (error instanceof Refusal) return error.field;
  if (!(error instanceof EngineError)) return undefined;
  return /^([a-z_]+): /.exec(error.message)?.[1];
}

/**
 * The same, after the words for what has not happened, such as "Not saved.".
 * When the connection was lost nobody knows whether it has.
 */
export const explainUndone = (undone: string, error: unknown): string =>
  undone === "" || hasCode(error, "connection_lost")
    ? explain(error)
    : `${undone} ${explain(error)}`;

/** One or two sentences about an error of `call`. Never empty. */
export function explain(error: unknown): string {
  if (error instanceof Refusal) return error.message;
  if (!(error instanceof EngineError))
    return "Something went wrong in Goober, and it can't say what.";
  return explainCode(error.code);
}

export function explainCode(code: string): string {
  return (
    known(code) ??
    // A newer engine. The code is the only thing that helps to look it up.
    `That didn't work, and Goober can't explain why. The reason is called "${code.slice(0, 64)}".`
  );
}

/** The end of "Not finished yet, because ...". */
export const explainBlock = (code: string | null): string =>
  (code !== null && known(code)) || "a file still holds some of the text";

export const hasCode = (error: unknown, code: string): boolean =>
  error instanceof EngineError && error.code === code;
