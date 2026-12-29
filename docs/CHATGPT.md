# Signing in with ChatGPT

Chat agents can use the user's ChatGPT plan through "Sign in with ChatGPT", the
route that OpenAI describes for open-source apps that run on the user's own
computer. This file says what OpenAI's pages said when this was built, what
Goober does with it, and where a page said nothing and Goober took the safer
choice. [SECURITY.md](SECURITY.md#signing-in-with-chatgpt) has the rules that
keep it safe.

The requests of the sign-in are in `crates/goober-chatgpt-auth`. The engine's
`services/chatgpt_auth.rs` has the sign-in, and `services/chatgpt_tokens.rs` keeps
the account, renews its tokens and signs out. The requests for a reply and for the
list of models are in `crates/goober-chat/src/provider/chatgpt.rs`, and
`services/providers_chatgpt.rs` gives them the sign-in.

## What the pages said, read on 2026-12-20

**Overview**, <https://developers.openai.com/siwc/token-sharing-open-source>

- The route is for "open-source and locally hosted apps". Paid or remotely
  hosted apps are sent to an interest form instead.
- Plan usage does not give access to the user's ChatGPT conversations or other
  account context.
- `ext_agent_host_id` is chosen and kept before the first sign-in, one per host,
  and is opaque: not an email, user id or anything that identifies the user.
  Accepted forms include `urn:uuid:` with a version 4 UUID. It is not a
  credential.
- Fresh `state`, `nonce` and PKCE values for each attempt; validate `state`;
  exchange the code with the issued or saved client id and PKCE; validate the id
  token and the granted scopes before storing anything.
- No terms specific to this route were on the page; it links to the general
  policies.

**Registration and sign-in**,
<https://developers.openai.com/siwc/token-sharing-open-source/sign-in>

- Authorize: `https://auth.openai.com/api/accounts/authorize`. Token:
  `https://auth.openai.com/api/accounts/oauth/token`. Issuer:
  `https://auth.openai.com`.
- Parameters: `response_type=code`; `client_id=dynamic_agent_client` on the
  first registration and the issued id afterwards; `agent_name_hint` only on the
  first registration (display text, not identity, the user can change it);
  `ext_agent_host_id`, required, kept and reused; `redirect_uri`; scopes
  `openid profile email offline_access resource.invoke chatgpt.tokens.use.direct`;
  `resource=https://api.openai.com/v1`; `state`; `nonce`;
  `code_challenge_method=S256` and the base64url SHA-256 challenge without
  padding. `id_token_hint` and `login_hint` are optional on a later sign-in.
- The redirect address is `http` on `127.0.0.1`, never `localhost`; the path has
  to match exactly and only the port may vary; the same address is used for the
  authorization and the exchange. Start the listener before opening the browser.
- The callback brings `code`, `state`, `scope` and, on a new registration, the
  issued `client_id` (example prefix `oaiapp_`). A later sign-in may leave the
  client id out; if it differs from the kept one, reject the result. A new
  registration without one is incomplete. `error=access_denied`: validate
  `state`, stop, exchange nothing. The page names no `iss` parameter.
- Exchange: a form POST with `grant_type=authorization_code`, `client_id`,
  `code`, `code_verifier`, the same `redirect_uri`, and `resource`. No client
  secret. `invalid_grant`: drop the code and start again.
- The id token is checked against OpenAI's published key set: issuer, audience
  equal to the issued client id, expiry and the saved `nonce`. `sub` is the
  account's identity; email is not. A returning account must have the same
  identity before its credentials are replaced.
- The granted scopes must include `chatgpt.tokens.use.direct` before any use.
- Credentials are kept per issued client id and identity, owner-only, never
  logged or committed. The sign-in button says "Continue with ChatGPT".
- The page does not say: the revocation address, the key set's address, the
  algorithm, any required header, the port range, or other error codes.

**OpenID configuration**, <https://auth.openai.com/.well-known/openid-configuration>

- Issuer `https://auth.openai.com`; the authorize and token addresses above;
  revocation `https://auth.openai.com/api/accounts/oauth/revoke`; key set
  `https://auth.openai.com/.well-known/jwks.json`; id tokens signed with
  `RS256` only; PKCE `S256` only; response type `code`.

**Token reference**,
<https://developers.openai.com/siwc/token-sharing-open-source/token-reference>

- The exchange answers with `access_token`, `refresh_token` (with
  `offline_access`), `id_token`, `token_type`, `expires_in`, `scope` and
  `earliest_refresh_at` (not described). The refresh token is never in the
  callback.
- An access token lasts an hour; a refresh token 30 days, and each refresh
  replaces it with a new one of 30 days.
- The access token's audience is `https://api.openai.com/v1` and it carries the
  client id and the scopes. An app does not need to read it.

**Accounts and sessions**,
<https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions>

- Each registration has its own client id. Email can be the same for two
  registrations and does not tell them apart.
- Show the active account in the settings; make it active only after its sign-in
  passed every check.
- Signing out keeps the client id and the host id for a later sign-in.
  Revocation: a form POST of the refresh token with
  `token_type_hint=refresh_token` and the client id; an empty 200 means done.
  If it cannot be confirmed, clear the tokens and tell the user.
- Refreshes of one session are serialized; the newest token is kept.
- Tokens never go in an address; an `id_token_hint` only to OpenAI's authorize
  address, and such an address is kept out of logs.
- For ChatGPT Plus the five-hour usage limit is shared by all apps that use the
  plan; Pro has none.

**Errors and recovery**,
<https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery>

- Codes of the API: `subscription_sharing_user_not_eligible` (403),
  `subscription_sharing_usage_limit_exceeded` (429: pause, link to the usage
  settings, assume no time of reset), `subscription_sharing_usage_unavailable`
  (503), `subscription_sharing_unsupported_capability` (400),
  `subscription_sharing_route_not_supported` (403),
  `subscription_sharing_invalid_user` (401),
  `chatpass_v2_scope_not_authorized` and
  `chatpass_v2_invalid_authorization_context` (403),
  `subscription_sharing_user_unavailable` (503). Before a stream opens an
  answer can be `{"detail": "..."}`, whose text is no stable code.
- Refresh: `invalid_grant`, `invalid_refresh_token`, `token_expired`,
  `refresh_token_expired`, `refresh_token_invalidated` and
  `refresh_token_reused` all mean the refresh token is unusable: clear it and
  sign in again with the kept client id. `invalid_client`: the client is wrong.
- Without `chatgpt.tokens.use.direct` the page keeps the sign-in and turns plan
  usage off. Never switch to another way of paying without the user. Never
  erase credentials for a passing network failure.
- OpenAI does not tell an app when the user disconnects it in ChatGPT.
- The page does not describe the callback's error format, a list of forbidden
  parameters, or whether credits are used after the plan's limit.

**UI and UX guidelines**, <https://developers.openai.com/siwc/ui-ux-guidelines>

- "Continue with ChatGPT" for the button that starts the sign-in; "Using ChatGPT
  plan" near the composer; "Manage usage" as the main action at a limit.
- The page shows a logo and gives no rules for it, and none for names.

**Preview limitations**,
<https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations>

- Requests need `store: false` and `stream: true`, `input` as a list, and
  `instructions` instead of system messages. `max_output_tokens`, `metadata`,
  `temperature`, `top_p`, `truncation`, `user`, `background`, `conversation`,
  `max_tool_calls` and `previous_response_id` (over HTTP) are not accepted.
- The page says nothing of how long the preview lasts, of rate limits, prompt
  caching, token counts or credits.

## Renewing and signing out, read on 2026-12-21

**Token reference**, the same page as above

- The answer to a refresh is a 200 with a new access token and a new refresh
  token, which has 30 days of its own. There is no limit to how often. An access
  token has `expires_in: 3600`. `earliest_refresh_at` is in the list of fields and
  is not explained.
- The page says nothing about using a refresh token twice, nor about ending one.

**Accounts and sessions**, the same page as above

- "Use standard OAuth refresh near access-token expiry." Refreshes of one session
  come one after the other, and the newest refresh token is the one to use.
- The refresh is a form POST to the token address with the kept `client_id`,
  `grant_type=refresh_token`, `refresh_token`, `resource`, and without `scope`.
- Signing out: stop the requests first, then revoke. An empty 200 is a yes, also
  for a token that was no longer good. After a network failure or a 5xx try again
  with growing pauses.
- Without a yes: clear the tokens, and tell the user that it was not confirmed.
- Revoking does not delete the registered client.

**Errors and recovery**, the same page as above

- The six codes that end a refresh token are in the list above. A 5xx or a 429 as
  the answer to a refresh is not on the page.

**Codex**, OpenAI's own open-source app that signs in to the same server,
<https://github.com/openai/codex/blob/rust-v0.146.0/codex-rs/login/src/auth/manager.rs>

- It renews an access token that ends within five minutes.
- It takes `refresh_token_expired` as run out, `refresh_token_reused` as already
  used and `refresh_token_invalidated` as revoked, and every 401 to a refresh as
  final. It treats every other failure as passing.

What Goober does with this:

| Moment | Goober |
|---|---|
| When it renews | When somebody needs a token that ends within five minutes, or that OpenAI answered 401 to. Never by itself, so a sign-in that nobody uses for 30 days runs out |
| How often a token is sent | Once. It is taken out of the Keychain first, where the entry then says that a renewal was not finished |
| No connection, so nothing was sent | The token goes back, and the user stays signed in |
| Sent, and no answer that says what became of it: a time-out, a lost connection, a 5xx, a 429, a stop of Goober | The user has to sign in again. The old token is not tried once more, because a second use can end the whole connection |
| `refresh_token_reused` | Sign in again (`reused`) |
| `token_expired`, `refresh_token_expired` | Sign in again (`lapsed`) |
| `invalid_grant`, `invalid_refresh_token` | Sign in again: `lapsed` when the token is 30 days old, else `disconnected` |
| `refresh_token_invalidated`, any other 401, any other refusal with a code | Sign in again (`disconnected`) |
| `invalid_client` | The same, and the next sign-in registers Goober again |
| A 401 to a request | One renewal. When the new token gets a 401 too while it should be good, sign in again (`disconnected`). A token that had run out by then is renewed as usual |
| The Keychain does not let go of the old token | It is not sent, and the user stays signed in |
| The Keychain does not take the new tokens | They are used from memory, the next use writes them again, and the user is told |
| Signing out | Everything stops, the Keychain's entry is deleted, and then OpenAI is asked to revoke, up to three times |
| Tokens that arrive after signing out or Cancel | Revoked and never stored. After Cancel of a second sign-in, when the first one of the same client goes on, only dropped |
| A token that was on its way to be renewed when the user signed out, and no answer came | "Could not confirm". The old token is not sent to be revoked: a yes would say nothing about the new one |

Not confirmed, because no page and no public code of OpenAI's says it:

- Whether revoking the refresh token also ends the access tokens that were made
  with it. One could be good for up to an hour. Goober overwrites its copy.
- Whether revoking ends one sign-in or every sign-in of the same client. So Goober
  does not revoke what is left of a second sign-in while the first is in use.
- Whether a second use of a refresh token ends the whole connection, or only fails.
- Whether a refresh token is still good after a 5xx, a 429 or a lost answer.
- What `earliest_refresh_at` means. Goober does not read it.
- Whether the answer to a refresh can have a `scope` or an `id_token`. A `scope`
  is checked if there is one, and an `id_token` is not read.
- Whether Goober is listed twice in ChatGPT's settings after signing out and in
  again, because the client is registered again.

## Replies and models, read on 2026-12-27

**Models and inference**, the page `models-and-inference` beside those above

- The models: `GET https://api.openai.com/v1/models` with the access token as
  bearer. The answer has a list `models`. The page's example takes those with
  `visibility == "list"`, and of each `slug` and `display_name`. It shows no answer.
- No model is named as the default or the best one to begin with.
- A reply: `POST https://api.openai.com/v1/responses`, "Set store to false and stream
  to true on each HTTP inference request in this flow." The example sends `model`,
  `input`, `store` and `stream`, and one item in `input` is
  `{"role": "user", "content": "text"}`.
- The events: `response.output_text.delta` with the text in `delta`,
  `response.completed`, `response.incomplete`, `response.failed` with a code in
  `response.error.code`, and `error` with a `message`. "Treat inference as
  successful only after receiving `response.completed`."
- Nothing left: `subscription_sharing_usage_limit_exceeded` or
  `subscription_sharing_usage_unavailable`, as a refusal or in `response.failed`, also
  after text has begun. "Do not assume the entire plan is empty or infer a reset time
  from this code alone."
- No field and no header says who paid for a reply or how much is left.

**Preview limitations**, the same page as above

- What the app itself wants to say goes into `instructions` or into a message of the
  `developer`. One with `role: "system"` is refused.
- `max_output_tokens`, `temperature`, `top_p`, `prompt_cache_retention` and the
  others in the list above have to be left out.

**API reference** of the Responses API, which is not about this route

- `content` is a text or a list, `role` one of `user`, `assistant`, `system` and
  `developer`, and `type` can be left out.
- `incomplete_details.reason` can be `max_output_tokens`, `max_messages`,
  `content_filter`, `steered` or `reasoning_deadline_exceeded`.

What Goober does with this:

| Moment | Goober |
|---|---|
| What is sent | `model`, `store: false`, `stream: true`, `instructions` and `input`, and for an agent that has some [its tools](#tools-read-on-2026-12-28). Nothing else. No longest reply, so Goober ends a reply itself that gets too long |
| Before anything is sent | The user has chosen both limits for plans, the plan is switched on, somebody is signed in, and the request is in the books. The list of models costs nothing and is in no book, and still isn't asked for before the limits are chosen, and only when the user wants to see it or starts a session that needs it |
| Who paid | It is told as "plan or credits" (`plan_or_credits`), because it was one of them and OpenAI doesn't say which. It counts for the limits, and has no amount. Only a request that OpenAI turned away because nothing is left, before there was any sign of the model, is told as the plan's |
| Nothing left | `plan_used_up`. Nothing is sent again by itself, no time is told, and nothing is remembered: the user's next try is a request. What was written until then stays |
| A 401 | One more try with a renewed token, and never a third |
| The first request of a reply is refused for its tools | One more without them, see below |
| Every other refusal, no connection, a time-out | One request, and no second one by itself |
| The end of the connection before `response.completed` | The reply is interrupted. What is there stays |
| The user signs out, or somebody else signs in | A reply that is being written ends at once, and nothing that was meant for the first sign-in goes out with the next |
| The user switches the plan off | A reply that is being written goes on to its end, and nothing new begins |
| Another way to pay | Never. Agents on the plan wait for the user, also when there is a key for OpenAI |
| The list of models | In OpenAI's order, only those with `visibility: "list"`. One without a `slug`, or with a `slug` that is no good as an id, is left out. One without a good `display_name` is shown by its id. None is the usual one. Goober asks for it only when the user opens the list in the app, or starts a session with the agent that Goober offers to somebody who has none. That one gets the first of the list. Then it is kept in memory for the sign-in that it came with, given at once, and renewed in the background when the user opens it and it is over an hour old |

**Goober can't ask before credits are used.** With the Claude plan it can, because the
program says when they begin to pay. OpenAI says it nowhere, neither before a request
nor in its answer. So the user reads before the sign-in that credits can be used if the
account has some, and what holds the agents afterwards are the two limits in requests.
No page names a way to say "only from the plan" in a request.

What OpenAI answers, and what Goober calls it. Every one of these is told to the user
with a way to go on, which can be a model with an API key:

| OpenAI's code | Goober's | Agents wait |
|---|---|---|
| `subscription_sharing_usage_limit_exceeded` | `plan_used_up` | yes |
| `subscription_sharing_usage_unavailable`, `subscription_sharing_user_unavailable` | `chatgpt_usage_unknown` | yes |
| `subscription_sharing_user_not_eligible` | `chatgpt_not_eligible` | yes |
| `subscription_sharing_route_not_supported`, all that begin with `chatpass_v2_` | `chatgpt_not_allowed` | yes |
| `subscription_sharing_unsupported_capability` | `chatgpt_unsupported` | yes |
| A 401 to the renewed token too | `chatgpt_sign_in_again` | yes |
| Any other refusal that Goober doesn't know | `chatgpt_unavailable` | yes |
| `response.failed` or `error` with any other code | `chatgpt_failed` | no |
| `response.incomplete`, whatever the reason | `chatgpt_incomplete` | no |

`model_not_found`, a 408, a 429 and a 5xx without one of these codes are called what
they are called with the other providers. A code that Goober doesn't know is in its log
when it is 1 to 64 of `a-z 0-9 _ . -`, and otherwise "unknown". What OpenAI wrote
beside it is in no log and no message.

Not confirmed, because no page says it. Goober takes each of them if it is there, and
nothing breaks if it isn't:

- That an earlier answer can go along as an item with `role: "assistant"`. Only the
  API reference has that.
- The names of the numbers of tokens, `usage.input_tokens` and `usage.output_tokens`.
- How long a conversation a model takes, and how much of it is cached.
- That a request that is turned away with "nothing left" takes nothing from credits.
- Other values of `visibility` than `list`. Those models are left out.

## Tools, read on 2026-12-28

**Preview limitations**, the same page as above

- Functions are taken only inside of a namespace. OpenAI's own tools that run at OpenAI
  are refused, and so are `tool_search` and `programmatic_tool_calling`.
- Beside the fields above it doesn't take `moderation`, `multi_agent`, `prompt`,
  `safety_identifier` and `top_logprobs`. It says nothing of `tool_choice`,
  `parallel_tool_calls`, `strict`, `include` and `reasoning`.

**The guides of the Responses API**, which are not about this route:
<https://developers.openai.com/api/docs/guides/function-calling>,
<https://developers.openai.com/api/docs/guides/reasoning> and
<https://developers.openai.com/api/docs/guides/migrate-to-responses>

- A namespace is `{"type": "namespace", "name", "description", "tools"}`, and each tool
  in it `{"type": "function", "name", "description", "parameters", "strict"}`. Without
  `strict` OpenAI tries to make the parameters strict by itself.
- A call is an item `function_call` with `call_id`, `name`, `arguments` as JSON in a text,
  and a `namespace`. What came of it goes back as an item `function_call_output` with
  the same `call_id` and an `output`.
- What the model has thought is an item `reasoning`. With `store: false` it has
  `encrypted_content`, which only OpenAI can read, and it has to go back together with
  the outputs. It is only sure to be whole in `response.output_item.done`.
- A text can have a `phase`, `commentary` or `final_answer`, which is to go back as well.
- `tool_choice: "none"` forbids a call.

What Goober does with this:

- An agent has the same tools as with an API key, under the same rules: which files it can
  see, how much, what is left out, and what the user has said yes to. They are in
  one namespace, `goober`, and run in Goober. Nothing of OpenAI's own is asked for.
- Each request that a reply takes is one for the limits and in the books. The conversation
  goes along every time, because OpenAI keeps none (`store: false`).
- The last request of a reply has the tools and `tool_choice: "none"`.
- A call is taken when it is whole. A name that wasn't offered, another namespace,
  arguments that are too long, a second call before the end of the first, or any other
  kind of item ends the reply as one that isn't understood, and nothing is looked up.
- What the model has thought is kept in memory until the reply is over, goes back to OpenAI
  and to nobody else, and is never shown or written down.
- When the first request of a reply is refused with `subscription_sharing_unsupported_capability`,
  or with a 400 about a field that begins with `tool`, Goober sends it once more without
  tools. OpenAI has done nothing for one that it refused. Goober remembers that for this
  model, and does without tools there until the user tries again. A later request of a
  reply isn't sent again, because it refers to calls.

Not confirmed, because no page says it:

- That `tool_choice: "none"` is taken together with a namespace.
- That a call can go back without the `id` that it had. The API reference has it as
  optional.
- Which models of a plan take tools. That is why Goober tries.

## What the user reads

The screens show these sentences as they are. They are in
`crates/goober-protocol/src/chatgpt_tokens.rs`, and a test compares the two.

Somebody has to sign in again (`again` in `chatgpt.sign_in_state`):

| Reason | Text |
|---|---|
| `lapsed` | Your sign-in with ChatGPT has run out because it wasn't used for 30 days. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan. |
| `unfinished` | Goober was renewing your sign-in with ChatGPT when it broke off, and can't tell whether OpenAI finished it. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan. |
| `reused` | OpenAI ended your sign-in with ChatGPT because an older copy of it was used. That can happen after a Mac is restored from a backup or moved to another one. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan. |
| `disconnected` | OpenAI no longer accepts your sign-in with ChatGPT. That happens, for example, when Goober is removed in ChatGPT's settings. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan. |

Somebody is signed in, and the new tokens are not in the Keychain (`notice`):

> You may have to sign in again after a restart. The Mac Keychain didn't let Goober save your renewed sign-in with ChatGPT. Until then everything works, and Goober tries to save it again the next time an agent uses it.

After signing out (`chatgpt.sign_out`, and `signed_out` in the state):

| `revocation` | Text |
|---|---|
| `confirmed` | You are signed out, and OpenAI confirmed that it ended the connection. |
| `unconfirmed` | Signed out here. Goober could not confirm that OpenAI revoked the connection; you can also remove it in ChatGPT's settings. |
| `nobody` | Nobody was signed in with ChatGPT. |

When `cleared` is false, this follows. After Cancel, when the Keychain keeps what
the sign-in had written, it is the `notice`. The screen offers "Sign out" then,
although nobody is signed in:

> The Mac Keychain didn't let Goober delete the sign-in, so it could be back after a restart. Unlock the Keychain, or allow Goober when macOS asks, and sign out once more.

`chatgpt.set_enabled` says whether agents may use the plan at all. Only the user can
turn it, and it is on until they turn it off. Turning it off signs nobody out and ends
nothing: a reply that is being written goes on to its end. While it is off no request
is made, none to renew the sign-in either, and no sign-in begins.

An agent that uses the plan can't go on, beside the four reasons above:

| Code | Text |
|---|---|
| `chatgpt_off` | Agents on a ChatGPT plan are switched off in Goober's settings. Switch them on there to use them. |
| `chatgpt_signed_out` | You aren't signed in with ChatGPT. Sign in to use agents on your ChatGPT plan. |
| `chatgpt_unreachable` | Goober couldn't reach OpenAI to renew your sign-in with ChatGPT. You are still signed in. Check your internet connection and try again. |
| `chatgpt_keychain` | The Mac Keychain didn't let Goober use your sign-in with ChatGPT. Unlock it, or allow Goober when macOS asks, and try again. |
| `chatgpt_setting_unread` | Goober couldn't read its own settings, so it didn't use your sign-in with ChatGPT. You are still signed in. Try again, and restart Goober if that doesn't help. |

## Where the pages were silent, and what Goober does

| Question | The pages | Goober |
|---|---|---|
| Algorithm of the id token | The configuration lists RS256 | RS256 only; `none` and every other is refused |
| Key set address | Only in the configuration | A constant; the configuration is never fetched |
| Callback path | An example, `/auth/callback` | That path, exactly |
| Port | "may vary" | One the system picks, on 127.0.0.1 |
| `iss` in the callback | Not named | Not read; the id token's issuer is checked |
| Scopes beyond those asked for | Not said | Refused (`chatgpt_scope_unknown`) |
| Sign-in without `chatgpt.tokens.use.direct` | Keep it, plan usage off | Refused and nothing kept (`chatgpt_scope_missing`): an account that cannot be used is not shown as signed in |
| A different account on a later sign-in | Check before replacing | Refused (`chatgpt_account_changed`); the kept one stays. Signing in as another account waits for sign-out |
| Clock skew | Not said | A minute either way |
| Error text | Not said | Only a code of 1 to 64 of `a-z 0-9 _ . -` is kept, otherwise "unknown"; descriptions never |
| Redirects from the token endpoint | Not said | Never followed |
| Name shown for the account | Not said which claim | `name`, else `email`, with hidden characters written out, cut to 64 characters |
| Host id after sign-out | Kept | Kept in the Keychain, one per data directory |
| Client id after sign-out | Kept | Deleted with the tokens, so that nothing about the account stays. The next sign-in registers a new client |

## Still open

- The terms of this route: none were found. The owner decided to go ahead with a
  notice before the sign-in, about training and credits.
- What OpenAI keeps of what agents read: for individual plans OpenAI may train
  on it unless the user opted out; what `store: false` changes is not stated.
- Whether credits are used once the plan's limit is reached, and whether there is a
  way to know that they were.
- How long the preview lasts.
- Who may use this route: one page says open-source and locally hosted apps, another
  one that the sign-in is offered to a select group of commercial partners.
- Everything here was tested against stand-ins on this Mac only: signing in,
  renewing, signing out, replies and the list of models. Nobody has done it with a
  real account yet. `chatgpt_live` in `crates/goober-chat` is a test for that which
  only runs when somebody asks for it, with a token of their own.
