# LiteLLM

[LiteLLM](https://docs.litellm.ai/) is a proxy that you run yourself. It takes
requests in one form and passes them on to whichever company you set it up for.
Goober can use it for chat agents, next to the companies it knows. Goober does not
install LiteLLM and changes nothing in its settings.

## Set it up

1. Start your LiteLLM.
2. In Goober, open Settings, Models and keys, and LiteLLM.
3. Enter the address, such as `http://localhost:4000`, and the key. If your LiteLLM
   needs none, choose "It needs no key".
4. Choose "Ask LiteLLM for its list", and check the models that agents may use. You
   can also add one by its name.
5. Enter what each model costs, for a million tokens. While a spending limit is on,
   a model without a price can't be used.
6. Make an agent, and pick LiteLLM as the place its model comes from.

## The address

- `https` works for any address. `http` works for this Mac only: `localhost`,
  `127.0.0.1` and `[::1]`.
- LiteLLM says at its start that it runs on `http://0.0.0.0:4000`. That is where it
  listens, and no address to go to. Use `http://localhost:4000`.
- `localhost` is always `127.0.0.1`. If your LiteLLM listens on IPv6 only, enter
  `http://[::1]:4000`.
- `/v1` at the end makes no difference. Another path stays, for a LiteLLM that runs
  below one.
- Goober trusts the certificates that your Mac trusts. It does not follow redirects
  and uses no proxy of your network settings.

## The key

Your key is in the Keychain of this Mac, for this one address. When you enter
another address, Goober deletes the key and asks for one. Until you have entered it,
or said that none is needed, nothing is sent to the new address.

Give Goober a key of its own with a budget in LiteLLM, if you can. It then holds
whatever else goes wrong.

With `http`, any program on this Mac that answers at this address gets your key and
messages. This can happen while your LiteLLM is not running.

## What it costs

Goober counts with the prices that you enter and with the tokens that LiteLLM
reports. So your spending limits are as good as these two. If LiteLLM reports more
than a request can have used, Goober doesn't believe it and counts the most the
request could have cost. If it reports too little, Goober can't tell.

If you leave out what cached text costs, Goober expects the dearest price that any
company has: the full price for reading it, and twice that for storing it.

## What Goober sends

- `POST /v1/chat/completions` with `model`, `messages`, `max_tokens`, `stream` and
  `stream_options: {"include_usage": true}`, and nothing else. LiteLLM refuses fields
  that the company behind a model does not know, unless `drop_params` is on.
- `GET /v1/models`, when you ask for the list or test the key.

What an agent reads goes to your LiteLLM, and from there to whichever company it
asks. Goober doesn't know which one that is.

## Agents that look things up

Agents can read the files of their project, once you have said yes to that. It is built
and not turned on yet: see [SECURITY.md](SECURITY.md#agents-reading-files). And an agent
can work on [plan documents](SECURITY.md#agents-and-plan-documents), once you have said
yes to that for this agent. This is what your LiteLLM gets then:

- The request also has `tools`, a list of functions that Goober runs itself. After a
  call come `tool_calls` and messages with the role `tool`, and with them what the
  model thought (`reasoning_content` or `thinking_blocks`), if LiteLLM gave it. The
  last request of a reply has `tool_choice: "none"`.
- If LiteLLM refuses the first request of a reply with 400, 404 or 422, Goober sends
  it once more without tools. Some routers behind it answer 404 when nobody who runs
  a model takes tools. A refused request costs nothing, and the user sees no error.
  Goober remembers it for this address and this model, and does without tools there until
  the user tries again. Another address or model begins anew.
- LiteLLM can also leave tools out without a word. Goober can't tell that from a model
  that did not need them, so such an agent is told that it may have none.
- Goober doesn't ask LiteLLM to cache anything, so each request of a reply can cost its
  full price.
- `GET /v1/model/info` says which models support tools. Many keys may not ask that.
  It is only a hint: what really happened goes first.

Models that OpenAI made for its Responses API can't use tools with an OpenAI key in
Goober, because Goober talks to OpenAI through Chat Completions, but the same model
behind a LiteLLM proxy may be able to. `crates/goober-chat/prices.toml` lists them,
with the page that says so and the day it was read.

## Where these facts come from

Read on 2026-12-20 in LiteLLM's documentation, and not tried with a real one:

| What | Page |
|---|---|
| The list of models, and that a key sees only its own | [Restrict Model Access](https://docs.litellm.ai/docs/proxy/model_access), [Model Discovery](https://docs.litellm.ai/docs/proxy/model_discovery) |
| Usage comes in a last piece without choices, before `[DONE]` | [Usage](https://docs.litellm.ai/docs/completion/usage) |
| `max_tokens` is taken for every company, and fields that one does not know are refused | [Input params](https://docs.litellm.ai/docs/completion/input) |
| What cached tokens are called | [Prompt caching](https://docs.litellm.ai/docs/completion/prompt_caching) |
| Errors, and that one in the middle of a reply has its status in `error.code` | [Error reference](https://docs.litellm.ai/docs/proxy/error_reference), [Exception mapping](https://docs.litellm.ai/docs/exception_mapping) |
| It listens on `0.0.0.0`, port 4000 | [CLI](https://docs.litellm.ai/docs/proxy/cli), [Quick start](https://docs.litellm.ai/docs/proxy/quick_start) |

What it does with tools was read on 2026-12-22 in [its source](https://github.com/BerriAI/litellm),
and not tried with a real one either: that it refuses `tools` with 400 for a model
that takes none, or leaves them out without a word when `drop_params` is on, where a
model's thinking is, and what `/v1/model/info` says.
