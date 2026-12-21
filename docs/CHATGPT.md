# Signing in with ChatGPT

Chat agents can use the user's ChatGPT plan through "Sign in with ChatGPT", the
route that OpenAI describes for open-source apps that run on the user's own
computer. This file says what OpenAI's pages said when the sign-in was built,
what Goober does with it, and where a page said nothing and Goober took the
safer choice. [SECURITY.md](SECURITY.md#signing-in-with-chatgpt) has the rules
that keep it safe.

The sign-in is in `crates/goober-chatgpt-auth` and the engine's
`services/chatgpt_auth.rs`. Refreshing a token, signing out, the provider that
uses the token and the screens come later.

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
| Host id after sign-out | Kept | Kept in the Keychain, one per data directory (signing out is not built yet) |

## Still open

- The terms of this route: none were found. The owner decided to go ahead with a
  notice before the sign-in, about training and credits.
- What OpenAI keeps of what agents read: for individual plans OpenAI may train
  on it unless the user opted out; what `store: false` changes is not stated.
- Whether credits are used once the plan's limit is reached.
- How long the preview lasts.
- The sign-in was tested against a stub on this Mac only. Nobody has signed in
  with a real account yet.
