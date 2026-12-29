// What went wrong, in words for the person who just did something. The engine's
// own messages are for whoever writes a client.

import {
  type ChatGptTrouble,
  LAYOUT_LIMITS,
  SKILL_LIMITS,
} from "@goober/protocol";
import { COMPANIES, yourPlan } from "../../settings/providers.ts";
import { EngineError } from "../../shell/engine.ts";
import { nameOf, PLAN_TOOLS } from "../../tools/names.ts";
import { DRAG_IT_BACK, FOLDER } from "../../workspaces/words.ts";

const TOOL = nameOf(PLAN_TOOLS.claude_plan);
const PLAN = yourPlan("claude_plan");

const KEYCHAIN =
  "The Mac Keychain didn't let Goober in. Unlock it, or allow Goober when macOS asks, and try again.";

/**
 * Agents on a ChatGPT plan. Those of Goober's own reasons are the words of
 * docs/CHATGPT.md. Where another model would help, a button beside the sentence says
 * so, because it isn't always there.
 */
const CHATGPT: Readonly<Record<ChatGptTrouble, string>> = {
  chatgpt_off:
    "Agents on a ChatGPT plan are switched off in Goober's settings. Switch them on there to use them.",
  chatgpt_signed_out:
    "You aren't signed in with ChatGPT. Sign in to use agents on your ChatGPT plan.",
  chatgpt_sign_in_again:
    "Your sign-in with ChatGPT is over. Sign in again to use agents on your ChatGPT plan.",
  chatgpt_unreachable:
    "Goober couldn't reach OpenAI to renew your sign-in with ChatGPT. You are still signed in. Check your internet connection and try again.",
  chatgpt_keychain:
    "The Mac Keychain didn't let Goober use your sign-in with ChatGPT. Unlock it, or allow Goober when macOS asks, and try again.",
  chatgpt_setting_unread:
    "Goober couldn't read its own settings, so it didn't use your sign-in with ChatGPT. You are still signed in. Try again, and restart Goober if that doesn't help.",
  chatgpt_usage_unknown:
    "OpenAI can't check your ChatGPT plan right now. Nothing is wrong with your sign-in. Try again in a moment.",
  chatgpt_not_eligible:
    "OpenAI doesn't let this ChatGPT account answer in other apps. You can sign in with another account.",
  chatgpt_not_allowed:
    "OpenAI doesn't let Goober use your ChatGPT plan for this. Sign out and in again once, and try again.",
  chatgpt_unsupported:
    "OpenAI didn't take what was sent. A newer Goober may help.",
  chatgpt_unavailable:
    "OpenAI said no, for a reason that Goober doesn't know. Try again later.",
  // Only at the end of a reply that had begun.
  chatgpt_failed: "OpenAI broke this reply off.",
  chatgpt_incomplete: "OpenAI ended this reply early.",
};

/** By the codes of docs/PROTOCOL.md and those that the app adds. */
const SENTENCES: Record<string, string> = {
  // The connection.
  not_connected:
    "Goober isn't connected to its engine right now. Try again in a moment.",
  connection_lost:
    "The connection was lost before the engine answered, so this may or may not have worked. Look before you try again.",
  too_many_requests: "Goober is busy with too much at once. Try again.",
  bad_request: "Goober couldn't send this to its engine.",
  no_click: "This takes a click of yours. Click it once more.",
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

  // Conversations.
  message_not_found: "This message isn't there any more.",
  burst_not_found: "This is over already.",
  message_empty: "There is nothing in it yet.",
  // Neither comes from what the user did. The app gives each message its id.
  client_id_invalid: "Goober's engine didn't take this message's id.",
  client_id_reused:
    "Another message was sent under this one's id, so it wasn't sent.",
  session_closed: "This session is closed. Open it again first.",
  nobody_to_answer:
    "Every agent here is archived, so nobody can answer. Bring one back, or start a new session.",
  question_answered: "This question has been answered already.",
  answer_not_offered:
    "An answer with what was read so far isn't possible any more. The agent can go on, or stop.",
  session_busy:
    "An agent is writing here, and is shown this. Wait until it is done, or stop it, and try again.",
  profile_text:
    "This is what you say about yourself. You can delete it in Settings, under You.",

  // Skills that go along with a message.
  skill_not_in_message: "The message has to begin with a slash and its name.",
  skill_not_found:
    "This skill isn't where it was any more. Type / to see what there is.",
  skill_too_large: `This skill is too long to send. Its file can have ${SKILL_LIMITS.bytes / 1024} KB at most, and ${SKILL_LIMITS.filled / 1024} KB with what you wrote in it.`,
  skill_not_text: "The file of this skill has something in it that isn't text.",
  skill_holds_key:
    "There is a private key in the file of this skill, so Goober doesn't send it. Take it out of there first.",
  skill_not_readable:
    "Goober can't read the file of this skill. It may be a link that leads to where Goober doesn't look, or a file that you have no permission for.",
  skill_only_by_user:
    "Only you can use a skill, and only in a message of yours.",
  skills_timeout:
    "Looking for skills took too long. The drive that they are on may be slow or gone.",
  message_without_skill: "No skill went along with this message.",

  // Threads.
  thread_not_found: "This thread isn't there any more.",
  thread_parked: "This thread is parked. Pick it up first.",
  thread_closed: "This thread is over, so nothing more can be done with it.",
  thread_depth_limit:
    "This thread is as deep as threads go. Branch from one further up.",
  branch_point_empty:
    "This reply ended before its first word, so nothing can begin there. Branch from the message before it.",
  branch_point_not_in_thread:
    "This was said in another thread. Branch from it there.",
  branch_point_not_ready:
    "Something up to this message is still being written or waits for its turn. Try again once that is done.",
  thread_empty:
    "Nothing has been said in this thread, so there is nothing to bring back. You can let it go.",
  thread_busy:
    "An agent is writing in this thread. Wait until it is done, or stop it, and try again.",
  merge_target_busy:
    "An agent is writing where this goes. Wait until it is done, or stop it, and try again.",
  merge_target_changed:
    "This would go somewhere else by now. Look again before you go on.",
  merge_stale:
    "Something in this thread has changed since you looked. Look again before you go on.",
  price_changed:
    "What this costs, who pays for it or who gets it has changed since you looked, so nothing was sent. Look at it again.",
  nothing_said:
    "Nobody has said anything here yet, so there is nothing to write from.",
  draft_running:
    "An agent is already writing a text for a coding tool from this conversation. Wait until it is done, or stop it.",

  // The plans of sessions.
  task_not_found: "This task isn't there any more.",
  task_changed:
    "This task says something else by now. Look at it again before you go on.",
  task_wrong_state:
    "Something was done to this task in the meantime, so this can't be done to it now.",
  task_limit:
    "There is no room for another task in this project. Mark some done, or drop what you don't need.",
  suggestion_stale:
    "This suggestion, or the task that it is about, has changed since you looked. Look at it again.",
  order_breaks_dependency:
    "One of these tasks comes after the other, so they can't stand the other way round.",
  check_stale:
    "Something was said or changed in the meantime, so nothing was taken over. Try again.",
  task_moved:
    "This task is in another plan by now, so it wasn't moved. Look at it again.",
  session_not_open:
    "This session is closed, so nothing can go into its plan or be handed off from it. Open the session again first.",
  confirmation_other_session:
    "You confirmed the plan of another session, so nothing was started here. Review the plan of this session first.",
  confirmation_not_found:
    "What you confirmed isn't there any more. Look at the tasks again.",
  tasks_changed: "The tasks aren't what they were when you looked at them.",
  tasks_not_seen:
    "Not every task was on the screen yet. Read on, and confirm them after that.",
  tasks_open: "There are open tasks in the plan. Look at them first.",
  no_tasks: "There is no task to confirm.",
  too_many_tasks:
    "These are more tasks than a coding tool can be started with. Leave some of them out.",
  task_text_deleted:
    "The words of one of these were deleted for good. Leave it out, or write it again.",

  // Decisions. A card says most of this itself, right where the click was.
  decision_not_found: "This question isn't there any more.",
  decision_stale:
    "This isn't what you saw any more, so nothing was decided. Look at it again.",
  decision_moved:
    "This question is in another plan by now, so it wasn't moved. Look at it again.",
  decision_wrong_state:
    "Something was done to this question in the meantime, so this can't be done to it now.",
  decision_limit:
    "There is no room for another question in this project. Answer some, or drop what you don't need.",
  answer_not_found: "This answer isn't there any more. Look at them again.",
  answer_unclear: "Goober's engine couldn't tell which answer you meant.",
  answer_repeated:
    "There is an answer like this already. Choose that one, or write another.",
  answer_count: "A question needs two to four answers.",
  question_repeated: "This project has a question like this already.",

  // The documents of a plan.
  document_not_found: "This document isn't there any more.",
  document_version_not_found: "This version isn't there any more.",
  document_changed:
    "Somebody else has changed this document in the meantime. Look at it again.",
  document_archived:
    "This document is in the archive. Take it out of there to change it.",
  document_moved:
    "This document is in another plan by now, so it wasn't moved. Look at it again.",
  document_too_long:
    "This is more text than one document can have. Put a part of it into another one.",
  document_too_many_lines:
    "These are more lines than one document can have. Put some of them into another one.",
  too_many_documents:
    "There is no room for another document in this project. Archive one that you don't need any more.",
  proposal_not_found: "This suggested change isn't there any more.",
  proposal_over: "This suggested change doesn't wait for you any more.",
  proposal_stale:
    "The text has changed since this was suggested, so the change doesn't fit it any more. Nothing was changed.",

  // On the way from a session to a coding tool.
  handoff_empty: "There is nothing to hand off yet.",
  handoff_too_large:
    "This is more than a coding tool can be started with. Leave some of it out.",
  handoff_waits:
    "Something from this plan already waits for a coding tool. Take that back first.",
  document_empty: "There is nothing in this plan document yet.",
  document_too_large:
    "With the plan document this is more than a coding tool can be started with. There is room for about 63 KB, and Goober never leaves out a part of it by itself.",
  brief_source_unknown:
    "Goober's engine doesn't know where this text comes from, so it is older than this window. Quit Goober and open it again.",
  placement_not_available:
    "It can't get a folder of its own. It can work in the folder of the project.",
  project_has_no_folder:
    "This project has no folder, and a coding tool needs one to work in.",
  folder_needed:
    "This project has several folders, and Goober can't tell which one is meant.",
  folder_not_in_project:
    "This folder isn't there any more, or doesn't belong to the project now.",
  repository_not_in_project:
    "The folder that this was for doesn't belong to the project any more.",
  preview_over:
    "This was on the page for too long, so Goober has looked at everything once more.",
  preview_stale: "Something keeps changing while Goober looks at it.",
  workspace_has_run:
    "A coding agent is at work in this folder already, and only one can be at a time.",

  // Terminals, coding agents and the tabs that they are in. The engine says the
  // same about the tabs, with other punctuation.
  terminal_not_found: "This terminal isn't there any more.",
  terminal_in_use: "This terminal is in use by another window of Goober.",
  too_many_terminals:
    "There is no room for another terminal. Close some that you don't need.",
  pty_unavailable:
    "Your Mac has no room for another terminal right now. Close one that you don't need, and try again.",
  size_out_of_range:
    "There is too little room for a terminal. Make the window larger, and try again.",
  coding_run_not_found: "This coding agent isn't there any more.",
  layout_stale:
    "The tabs were changed in another window in the meantime. They are shown as they are now, so do it again if you still want to.",
  layout_too_deep:
    "This pane can't be split any further. Put the tab into a pane that is there, or close one.",
  layout_too_many_tabs: `There is room for ${LAYOUT_LIMITS.tabs} tabs. Close one that you don't need.`,
  layout_too_many_programs: `There is room for ${LAYOUT_LIMITS.programs} terminals and coding agents side by side. Close one of these tabs, or use another session.`,
  layout_invalid:
    "Goober's engine didn't take this arrangement, so the tabs stay as they were.",
  tab_not_allowed:
    "This can't be opened here. A new session takes it as soon as it has its first message.",
  tab_not_found:
    "One of the tabs shows something that was deleted or that belongs elsewhere, so the tabs stay as they were.",
  tab_elsewhere:
    "This terminal or coding agent is open in another session. Go there, or close its tab there first.",
  tab_is_coding_run:
    "This terminal belongs to a coding agent and has no tab of its own. Open the agent's tab.",
  program_not_found: "This terminal or coding agent isn't there any more.",
  pane_not_found:
    "The pane that it should go to isn't there any more. Choose another one.",
  drawer_invalid:
    "Goober's engine didn't take this, so what is beside the tabs stays as it was.",
  file_path_too_long: "The path of this file is too long for a tab.",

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
  identifier_unknown: "Goober doesn't know this color or icon.",

  // Coding tools. The same words for each of them, because an error doesn't say
  // which one it is about.
  coding_tool_unknown: "Goober can't start this coding tool.",
  tool_unknown: "Goober can't start this coding tool.",
  coding_tool_not_found:
    "Goober doesn't find this coding tool on this Mac. Settings, Coding tools says how to go on.",
  coding_tool_silent:
    "This coding tool didn't say which version it is. Settings, Coding tools says how to go on.",
  coding_tool_too_old:
    "This coding tool is too old for Goober. Update it, and try again.",
  codex_version_unsupported:
    "This version of the coding tool doesn't take what Goober passes to it. Update it, and try again.",
  login_shell_silent:
    "Your login shell didn't finish starting, so Goober couldn't look for anything. Open a new terminal window to see what it waits for.",
  run_busy: "This coding tool is at work.",
  run_has_background_work: "Something still goes on in this coding tool.",
  run_background_unknown:
    "Goober can't tell whether something still goes on in this coding tool.",
  run_not_running: "This coding tool has ended already.",
  session_id_unverified:
    "Goober doesn't know which conversation this coding tool was in, so it can't go on with it. In a new one you can choose from the older ones yourself.",
  coding_tool_path_invalid:
    "Enter the full path. It begins with / or ~/, and has no quotes around it.",
  coding_tool_path_missing:
    "There is nothing at this path. Check the spelling, and leave out quotes and backslashes.",
  coding_tool_path_folder:
    "That's a folder. Add the name of the program that is in it.",
  coding_tool_path_not_program: "This file isn't a program that you can run.",
  coding_tool_path_other_program:
    "This file isn't named like the tool's own program, and Goober would start whatever it is. Enter the path of the tool itself.",

  // Agents of a channel or session.
  too_many_agents: "That's more agents than can take part.",
  agent_twice: "One of the agents is in the list twice.",
  agent_archived: "One of the agents is archived. Bring it back first.",
  agent_in_session: "This agent takes part here already.",
  agents_required:
    "Nobody would answer there. Add an agent to the channel or the project first.",
  lead_not_in_agents: "Whoever answers by default has to be in the channel.",

  // States.
  channel_archived: "This channel is archived. Bring it back first.",
  channel_not_archived: "Archive the channel first.",
  channel_in_use:
    "A project in this channel is open. Close it, or move it to another channel, and try again.",
  channel_purged:
    "The name of this channel was deleted for good, so it can't come back or get another one.",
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

  // Repositories.
  repository_not_found: "This repository isn't in Goober any more.",
  repository_removed:
    "The files are gone, and so is their repository. Add the repository again and make a new project.",
  repository_exists: "Goober has this repository already.",
  repository_in_use: "An open project uses this repository. Close it first.",
  repository_has_trashed_workspaces:
    "A workspace from this repository is in the Trash. Put it back or give it up first.",
  not_a_work_tree:
    "This isn't the top folder of a git repository. Choose the folder that has the repository's files in it.",
  repository_unreadable:
    "Git can't read this repository. Run git status in it to see why.",
  repository_too_large:
    "This repository has more branches, tags or files than Goober can read.",
  repository_incomplete:
    "This copy of the repository lacks some of its files. Run git fetch in a terminal first, because Goober can't get those.",
  repository_has_config_hooks:
    "The git settings of this repository, or your own, start programs by themselves, so Goober doesn't use it.",
  submodules_unsupported:
    "This repository has submodules in it, and Goober can't work with those yet.",
  repository_missing: "The folder of the repository isn't where it was.",
  repository_changed: "Another repository is in this one's folder now.",
  repository_busy:
    "Goober is making another workspace from this repository. Try again in a moment.",

  // What is new at its remotes.
  fetch_own_settings:
    "This repository has its own settings for how git reaches its remotes. An agent could have written them, so Goober leaves this to you: run git fetch in a terminal.",
  fetch_no_remote: "This repository has no remote to fetch from.",
  fetch_running: "Goober is fetching this already. It can take a while.",
  fetch_unreachable: "Goober couldn't reach it. Check your connection.",
  fetch_no_access:
    "It didn't let git in, or wanted to ask you something. Run git fetch in a terminal once.",
  fetch_protocol:
    "Goober only fetches over https and ssh. Run git fetch in a terminal.",
  fetch_failed: "It didn't work. Run git fetch in a terminal to see why.",
  fetch_left_out: "Goober fetches from ten remotes at most.",
  fetch_changed:
    "It leads to another place than a moment ago. Look at where it goes, and fetch again if that is right.",
  fetch_linked:
    "There is a link in the repository's git folder where new branches are written, and it could lead anywhere. Run git fetch in a terminal.",
  link_not_pull_request:
    "That isn't the link of a pull request. One looks like https://github.com/acme/shop/pull/12.",
  pull_request_elsewhere:
    "This pull request is of another repository. Choose that one above.",
  pull_request_not_found:
    "There is no pull request with this number, or you may not see it.",

  // What a worktree starts from, and what it is called.
  base_ref_invalid: "That can't be the name of a branch, a tag or a commit.",
  base_ref_not_found:
    "The repository has no branch, tag or commit with this name.",
  base_ref_detached:
    "The repository isn't on a branch right now, so say which one to start from.",
  branch_invalid: "Git doesn't allow this name for a branch.",
  branch_exists: "The repository has a branch with this name already.",
  branch_blocked:
    "A branch with a similar name is in the way, so git can't make this one.",
  branch_not_made: "Git couldn't make the branch.",
  branch_not_followed:
    "Git can't tell which remote this branch is from. Make a new branch, and start it from this one.",
  workspace_name_invalid:
    "A folder gets this name, so it needs a letter or a number in it, and can't start with a dash.",
  path_exists:
    "There is a workspace with this name already. Pick another name.",

  // Making a worktree and setting it up.
  workspace_not_found: "This workspace isn't there any more.",
  workspace_missing: "The folder of this workspace isn't where it was.",
  workspace_incomplete:
    "Git didn't finish making this workspace, so files can be missing. Move it to the Trash, and then make it again from its branch.",
  workspace_busy:
    "Goober is still busy with the files of this project. Try again in a moment.",
  workspace_not_ready:
    "The folder of this project can't be used right now. The page of the project says why.",
  workspace_is_folder:
    "This project works in a folder of yours, so there is nothing to set up.",
  worktree_not_made: "Git couldn't make the workspace.",
  checkout_filter_failed:
    "A filter that the repository uses for its files failed, for example Git LFS. Check that its program is installed, then try again.",
  disk_full: "There isn't enough room on the disk.",
  git_missing:
    "There is no git on this Mac. Running xcode-select --install in a terminal gets one.",
  git_too_old: "The git on this Mac is too old for this.",
  git_not_started: "Goober couldn't start git.",
  git_timed_out: "Git took too long, so Goober stopped it.",

  // What is in a folder. macOS can be slow to begin with telling what changes
  // there. That is no trouble with the folder, and is tried again by itself.
  file_not_found: "This isn't there any more.",
  file_not_readable:
    "Goober can't open this. macOS may have to allow it first, in System Settings, Privacy & Security.",
  file_not_downloaded:
    "This is only online so far. Open it in Finder once, and macOS gets it.",
  file_is_link: "This is a link, and Goober doesn't follow those.",
  file_not_a_folder: "This isn't a folder any more.",
  file_not_regular: "This isn't a file with something in it to show.",
  file_in_git: "Git keeps this for itself, so Goober doesn't show it.",
  file_path_invalid: "This doesn't lead to anything in the project's folder.",
  files_timeout: "Reading this folder took too long.",
  search_empty: "There is nothing to look for yet.",
  search_too_long: "This is too long to look for. 200 characters are the most.",
  search_several_lines: "Goober looks for a text within one line only.",
  search_for_key:
    "This looks like a password or a key, and Goober doesn't search for those.",
  ignored_unknown:
    "Git couldn't say which files it ignores, so nothing was looked through.",
  watch_limit: "Goober follows the changes in other folders right now.",
  watch_failed: "Goober isn't told yet what changes in this folder.",
  not_subscribed: "Goober isn't told yet what changes in this folder.",

  // Comments on what is in a file.
  comment_not_found: "This comment isn't there any more.",
  comment_empty: "There is nothing in it yet.",
  comment_changed:
    "This comment was changed in another window. Look at it again first.",
  comment_queued: "This comment waits to be sent. Cancel that first.",
  comment_sent:
    "This comment was sent, so it can't be changed. Write another one.",
  comment_done:
    "This comment is done, so it can't be changed. Write another one.",
  review_full:
    "There's no room for more comments in this folder. Mark some as done first.",
  nothing_to_send: "There is nothing to send.",
  comment_not_draft:
    "One of these comments was sent or deleted in another window. Close this to see which ones are left.",
  review_too_long:
    "This is far more than can be sent at once. Make some of it shorter.",
  prompt_too_long:
    "This is more than a coding tool can get at once. Leave some of it out.",
  review_target_unknown:
    "Goober's engine doesn't know who this goes to, so it is older than this window. Quit Goober and open it again.",
  run_not_in_workspace: "This coding agent doesn't work in this folder.",
  session_not_in_project:
    "This session is about another project than the comments.",
  send_by_hand:
    "Goober can't send this by itself any more. Cancel it, and then send it again to copy the text.",
  conversation_changed:
    "The coding tool is in another conversation now, so nothing was sent. Look at it again.",
  send_not_found: "This isn't waiting any more.",
  send_is_over: "This was sent or cancelled already.",
  send_on_its_way: "This is being sent right now.",
  lines_out_of_range: "A comment can be about 200 lines at most.",
  quote_has_other_lines:
    "Goober couldn't tell which lines this is about. Choose them again.",

  // What has changed there.
  diff_unavailable: "This folder isn't in a git repository.",
  diff_timeout: "Git took too long to say what has changed.",
  compare_unavailable:
    "Goober didn't begin a branch in this folder, so it can only be compared with the last commit.",
  base_commit_gone:
    "The commit where this branch began isn't in the repository any more. You can still compare with the last commit.",
  file_changing: "This file keeps changing. Try again in a moment.",
  file_changed: "This file has just changed. Look at it again first.",
  too_many_files: "That's more files than Goober can ask about at once.",
  workspace_git_changed:
    "The git files in this folder lead to another repository now, so Goober doesn't ask git about it.",
  workspace_git_unknown:
    "This folder is in a repository that doesn't know it, or that belongs to somebody else, so Goober doesn't ask git about it.",

  command_characters:
    "The command has characters in it that hide or reorder text. Type it again.",
  item_stale:
    "This was changed a moment ago, so nothing was done. Look at it again.",
  setup_running: "The setup is still running.",
  setup_not_failed: "The setup didn't fail, so there is nothing to try again.",
  setup_not_defined:
    "The repository isn't in Goober any more, and its setup went with it.",
  setup_log_not_read: "Goober couldn't read the log of the setup.",
  setup_log_not_deleted:
    "The log of the setup couldn't be deleted, so nothing was. Try again.",
  engine_stopping:
    "Goober's engine is ending and starts nothing new. Try again in a moment.",

  // How a setup ends.
  setup_command_failed: "The command didn't work.",
  setup_cancelled: "It was stopped before it was done.",
  setup_timed_out:
    "It took longer than a setup may, so Goober stopped it. Settings, Workspaces has the time.",
  engine_stopped: "Goober's engine ended before it was done.",
  setup_not_started: "Goober couldn't start the command.",
  setup_log_not_written:
    "Goober couldn't write down what the command prints, so it didn't run it.",
  setup_interrupted: "Something went wrong in Goober in the middle of it.",

  // Moving a workspace to the Trash. Nothing was moved.
  workspace_in_use:
    "Something that Goober started still works in this folder: a terminal, a coding session, the setup, or an agent that is writing a reply. End it first.",
  workspace_not_ours: "Goober didn't make this folder, so it doesn't move it.",
  workspace_not_recognized:
    "What is in this place now isn't the workspace that Goober made, or git has lost track of it. Get the workspace back first, or forget the project and move the folder yourself.",
  workspace_locked:
    "Somebody locked this workspace with git worktree lock. Unlock it with git worktree unlock first.",
  workspace_has_nested_worktree:
    "Another git worktree is inside this folder, or a repository that has worktrees elsewhere. Moving the folder would break them, so move those away first.",
  workspace_has_other_project:
    "The folder of another project, or a repository from Goober's list, is inside this folder. Move that away first.",
  workspace_trashed: "The folder is in the Trash already.",
  workspace_unreadable:
    "The drive with this folder doesn't answer. Attach it, and try again.",
  trash_failed:
    "macOS couldn't move the folder to the Trash. It is where it was, and nothing in it has changed.",
  commits_not_kept:
    "There are commits here that are on no branch, and git couldn't make one for them. So the folder stays where it is.",

  // Getting one back.
  workspace_not_trashed: "The folder isn't in the Trash.",
  trash_place_unknown: `Goober doesn't know where in the Trash the folder is. ${DRAG_IT_BACK}`,
  not_in_trash: `The folder isn't in the Trash any more. If you put it back yourself, choose ${FOLDER.rebuild}, and Goober takes it as it is. If it was deleted, that makes a new one from the branch.`,
  trash_not_allowed: `macOS doesn't let Goober into the Trash. ${DRAG_IT_BACK}`,
  not_restored: `The folder couldn't be put back, so it is still in the Trash. ${DRAG_IT_BACK}`,
  reattach_unavailable: `Git can't take this folder back as it is. Nothing in it has changed. Move it somewhere else, choose ${FOLDER.rebuild} for a new one from the branch, and copy over what you need.`,
  workspace_unfinished_work:
    "Git is in the middle of a rebase or a merge here, or has submodules of it. Put the folder back to go on with that. A new one would lose it.",

  record_not_cleared:
    "Git still has a record of the old folder, and couldn't let go of it.",

  // The branch of a workspace that is gone, or one to open.
  branch_not_found: "This branch isn't in the repository any more.",
  branch_checked_out:
    "The branch is checked out somewhere else. Switch to another one there first.",
  branch_not_merged:
    "The branch has commits that are nowhere else, so it stays.",
  branch_moved: "The branch has new commits since a moment ago, so it stays.",

  // Files that are copied into a worktree.
  copy_not_ignored_in_workspace:
    "On this branch git doesn't ignore the file, so a commit could include it. Take it off the list, or add it to .gitignore on the branch.",
  copy_path_outside: "This isn't a file inside the repository.",
  copy_symlink:
    "This file is a link, or lies behind one, and Goober doesn't copy those.",
  copy_not_regular: "Name one file. Folders and patterns aren't copied.",
  copy_not_found: "There is no such file in your checkout.",
  copy_not_ignored:
    "Git doesn't ignore this file, so it is in the workspace already or should be committed.",
  copy_too_large: "This file is too large to copy.",
  copy_too_many: "Those are more files than Goober copies.",
  copy_twice: "One of the files is in the list twice.",
  copy_failed: "The file couldn't be copied.",

  // Where worktrees are made.
  workspace_root_invalid:
    "Choose a folder whose path has no spaces in it. Some developer tools break on them.",
  workspace_root_outside: "Workspaces can't be in this folder. Choose another.",
  workspace_root_unsafe:
    "This folder has to belong to you, and nobody else may be able to change it.",
  workspace_root_changed:
    "The folder for workspaces was moved or replaced. Choose it again.",
  workspace_root_not_writable: "Goober can't write to this folder.",
  workspace_root_in_repository:
    "This folder is inside a git repository. Choose one outside.",
  workspace_root_in_project:
    "The folder of a project is inside this one, or around it. Choose another.",
  workspace_folder_failed: "Goober couldn't make the folder for the workspace.",

  // Keys.
  key_invalid:
    "That doesn't look like a key. A key has no spaces or line breaks in it.",
  no_key: "There is no key for this provider yet.",
  key_undecided: "Enter the key for this address, or say that it needs none.",
  key_has_an_address: "The key for LiteLLM is entered with its address.",

  // LiteLLM. Nothing was saved or sent.
  address_scheme: "Start the address with http:// or https://.",
  address_credentials:
    "The address can't have a name or a password in it. The key has a field of its own.",
  address_not_encrypted:
    "http works only for an address on this Mac. For any other, use https.",
  address_unspecified:
    "0.0.0.0 is where LiteLLM listens, and not an address to go to. Use http://localhost with the same port.",
  address_invalid:
    "That isn't an address that Goober can use. It looks like http://localhost:4000.",
  no_address: "Goober doesn't know where your LiteLLM is yet.",
  model_not_chosen: "This model isn't one of those you use from LiteLLM.",
  keychain_denied: KEYCHAIN,
  keychain: KEYCHAIN,
  secret_store_failed: KEYCHAIN,
  secret_not_text:
    "What the Keychain has under this name isn't a key. Add the key again.",

  ...CHATGPT,

  // Money.
  limits_not_set: "Choose both limits in dollars first. Either can be off.",
  amount_too_large: "That's too much. The most is a million dollars.",
  price_unknown:
    "Goober doesn't know what this model costs, and can't keep to your limits without that.",
  daily_stop:
    "This could pass your limit for today, so nothing was sent. Raise the limit or try again tomorrow.",
  ask_to_continue:
    "This could cost more than the amount you want to be asked about, so nothing was sent.",

  // What a monthly plan pays for.
  plan_limits_not_set:
    "Choose both limits for your plans first. Either can be off.",
  number_too_large: "That's too many. The most is 100,000 requests.",
  plan_daily_stop:
    "Your plans have had as many requests today as you allow, so nothing was sent. Raise the limit or try again tomorrow.",
  plan_ask_to_continue:
    "This takes more requests than the number you want to be asked about, so nothing was sent.",
  plan_used_up:
    // Also when something was written before that, and for a plan of either kind.
    "Your plan has no usage left for this right now. Try again later.",
  paid_by_plan: "Your plan pays for this model, so it has no price.",

  // The program that answers for a Claude plan, and how it is signed in.
  plan_off:
    "You don't use that plan in Goober now. Use it again under Models and keys.",
  plan_tool_missing: `Agents on ${PLAN} answer through ${TOOL}, and it isn't on this Mac. Install it and try again.`,
  plan_tool_too_old: `The ${TOOL} on this Mac is too old for agents on ${PLAN}. Update it and try again.`,
  plan_tool_not_original: `Goober only starts a ${TOOL} that is signed by ${COMPANIES.anthropic}, and this one isn't. A script that starts it isn't either. Install the original and try again.`,
  plan_tool_not_safe: `Somebody else on this Mac can change your ${TOOL}, or it is being changed right now, so Goober doesn't start it. Install it where only you can change it, and try again.`,
  plan_tool_silent: `${TOOL} didn't start or didn't answer, so nothing was sent. Try again in a moment.`,
  plan_signed_out: `${TOOL} isn't signed in now. Sign in with your plan and try again.`,
  plan_other_sign_in: `${TOOL} isn't signed in with a plan now, so nothing was sent. Sign in with your plan and try again.`,
  plan_usage_credits:
    "Your plan is used up. Going on uses your usage credits, which cost money, so nothing was sent.",
  plan_pays_by_key: `${TOOL} would have paid with an API key and not with your plan. Goober stopped it before it had read anything. Sign in with your plan and try again.`,
  plan_paid_by_key: `${TOOL} used an API key and not your plan, so this reply may have been paid with that key. Goober stopped it. Sign in with your plan and try again.`,
  plan_tool_not_clean: `${TOOL} came with tools of its own, although Goober had asked for none, so Goober stopped it. Another version may help. Update it and try again.`,
  plan_tool_not_allowed: `Your organization's settings for ${TOOL} don't allow what Goober needs. Ask whoever looks after them, or use another model.`,
  plan_tool_unfit: `The ${TOOL} on this Mac doesn't take what Goober says to it. Another version may help. Update it and try again.`,
  plan_call_unreadable:
    "The model asked for a file or a document in a way that nobody can read. That can happen once in a while. Try again.",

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
    "There is no such model, or your key or your plan doesn't include it.",
  rejected: "The provider didn't accept the request.",
  provider_failed: "Something went wrong at the provider. Try again later.",
  redirected:
    "The provider's address led somewhere else, and Goober doesn't follow.",
  unreachable: "Goober couldn't reach the provider. Are you online?",
  // Also when something with a workspace was stopped half way.
  interrupted: "It broke off in the middle. Look how it is now, and try again.",
  timed_out: "The provider took too long to answer. Try again.",
  bad_response: "The provider's answer made no sense to Goober.",
  bad_key: "The key has characters in it that can't be sent. Replace it.",
  context_full: "The provider says the request is too long for this model.",
  provider_unavailable: "Goober couldn't set up a connection to the provider.",

  // Why a deletion isn't finished.
  database_in_use: "something is still reading Goober's files",
  search_index_not_clean:
    "some of its words are still being taken out of the search index",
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
export const explainUndone = (
  undone: string,
  error: unknown,
  why: (error: unknown) => string = explain,
): string =>
  undone === "" || hasCode(error, "connection_lost")
    ? why(error)
    : `${undone} ${why(error)}`;

/** One or two sentences about an error of `call`. Never empty. */
export function explain(error: unknown): string {
  if (error instanceof Refusal) return error.message;
  if (!(error instanceof EngineError))
    return "Something went wrong in Goober, and it can't say what.";
  return explainCode(error.code);
}

/** Whether there are words for it, and not only its name. */
export const isKnown = (code: string): boolean => known(code) !== undefined;

export function explainCode(code: string): string {
  return (
    known(code) ??
    // A newer engine. The code is the only thing that helps to look it up.
    `That didn't work, and Goober can't explain why. The reason is called "${code.slice(0, 64)}".`
  );
}

/**
 * About what an agent was to write in a session beside its replies. Nobody is asked
 * about usage credits there, but a yes to a message in that session is good for it.
 * `orElse` is the other way that the screen offers.
 */
export const explainAside = (
  error: unknown,
  agent: string,
  orElse: string,
): string =>
  error instanceof EngineError
    ? explainCodeAside(error.code, agent, orElse)
    : explain(error);

export const explainCodeAside = (
  code: string,
  agent: string,
  orElse: string,
): string =>
  code === "plan_usage_credits"
    ? `Your plan is used up, so nothing was sent. Send ${agent} a message in this session to use your usage credits, which cost money, or ${orElse}.`
    : explainCode(code);

/** The end of "Not finished yet, because ...". */
export const explainBlock = (code: string | null): string =>
  (code !== null && known(code)) || "a file still holds some of the text";

export const hasCode = (error: unknown, code: string): boolean =>
  error instanceof EngineError && error.code === code;
