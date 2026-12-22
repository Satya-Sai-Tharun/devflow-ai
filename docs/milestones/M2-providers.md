# M2. Providers

**Goal:** the engine can hold a conversation with tools, streaming, through Anthropic or any OpenAI-compatible server, and turns every failure into one of a few known errors.

**Read:** [`AGENT_RUNTIME.md`](../AGENT_RUNTIME.md#2-provider-interface) section 2.

**Before 2.2 and 2.3, read the provider's current documentation.** Formats, model names and prices change, and this file deliberately does not state them. Note the page and the date in the test fixture's header. In Claude Code, load the `claude-api` skill for 2.2.

**Mistakes to expect:** a stream cut in the middle of a multi-byte character; an error sent inside a stream that began with status 200; tool input that is not valid JSON; a server that says it is compatible and leaves out `usage`; a proxy that answers with HTML.

## 2.1 Neutral types and the fake provider

**Files:** create `engine/src/provider/mod.rs`, `engine/src/provider/fake.rs`.

**Interface:** the trait and types in `AGENT_RUNTIME.md` section 2, and:

```rust
pub struct Fake { /* script, recorded requests */ }
impl Fake {
    pub fn new(script: Vec<Step>) -> Self;
    pub fn requests(&self) -> Vec<Request>;
}
pub enum Step { Reply(Reply), Error(ProviderError), Hang }
```

**Tests first**
- [x] `blocks_round_trip_through_json`: the stored form of each `Block`, compared with a literal, because it is saved in the database.
- [x] `the_fake_streams_text_then_returns_the_reply`.
- [x] `the_fake_fails_the_test_when_the_script_is_over`.
- [x] `dropping_a_hanging_call_ends_it`.

**Build**
- [x] `Fake` is behind the feature `fake-provider`, which the tests turn on.

**Check:** `cargo test -p devflow-engine provider`.

## 2.2 Anthropic

**Files:** create `engine/src/provider/sse.rs`, `engine/src/provider/anthropic.rs`, `engine/tests/provider_anthropic.rs`, `engine/tests/fixtures/anthropic/`.

**Interface**

```rust
pub struct SseReader;                   // bytes in, events out
impl SseReader { pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError>; }
pub struct SseEvent { pub event: String, pub data: String }
impl Anthropic { pub fn new(client: reqwest::Client, base_url: Url, key: ApiKey) -> Self; }
// The client comes from provider::http_client(&base_url): no redirects, and no proxy for plain http.
```

**Tests first,** for `SseReader`
- [x] `any_split_gives_the_same_events`: feed a fixture whole, then byte by byte.
- [x] `comments_and_both_line_endings_are_handled`; `several_data_lines_are_joined`.
- [x] `an_endless_line_is_refused` at 10 MiB.

**Tests first,** against a local server that replays fixtures
- [x] `text_is_streamed_and_returned`; `two_tool_calls_in_one_reply_keep_their_order`.
- [x] `the_request_matches_the_documented_format`: compare the whole JSON with a fixture that has a system prompt, tools, a tool result and an error result.
- [x] `signed_blocks_are_returned_unchanged`: an `Opaque` block goes back exactly, and is left out for another provider.
- [x] `the_unchanged_beginning_is_marked_for_caching`: instructions with tools, and the last message.
- [x] `usage_separates_cached_tokens`.
- [x] `an_error_inside_the_stream_is_an_error`; `a_stream_without_its_end_is_unavailable`, never a short success.
- [x] `each_status_maps_to_its_error`: 400, 401, 403, 404, 413, 429 with and without `retry-after`, 500, 529, an HTML body, a refused connection.
- [x] `broken_tool_input_is_a_bad_reply`.

**Build**
- [x] `reqwest` with rustls and streaming. Connect limit 10 s, 120 s without a byte, no overall limit. No redirects, so that a key never follows one.

**Check:** the tests; then once by hand with a real key: `cargo run -p devflow-engine --example ask -- anthropic "Say hello"` prints text as it arrives, and usage. The example reads `DEVFLOW_API_KEY`.

## 2.3 OpenAI-compatible

**Files:** create `engine/src/provider/openai.rs`, `engine/tests/provider_openai.rs`, `engine/tests/fixtures/openai/`.

**Interface:** `OpenAi::new(client, base_url, Option<ApiKey>, Quirks)`. `Quirks` holds only differences that a fixture proves.

**Tests first:** the list of 2.2 where it applies, and
- [x] `tool_arguments_arriving_in_pieces_are_joined`, for two calls whose pieces alternate.
- [x] `each_tool_result_is_its_own_message_after_its_call`.
- [x] `missing_usage_is_estimated_and_marked`: 1 token per 3 characters, and `Usage.estimated` is true.
- [x] `missing_call_ids_are_made_up`, unique within the task.
- [x] `no_key_sends_no_authorization_header`.
- [ ] One recorded conversation with a tool call for each of OpenAI, Gemini, OpenRouter, Ollama and LM Studio. Only Ollama is recorded; the other fixtures are written from documentation.

**Build**
- [x] Remove keys, account IDs and personal data from recordings.

**Check:** the tests; then by hand against a local Ollama and one hosted provider, with the `ask` example. State which ones you tried.

## 2.4 Presets, connection test and retries

**Files:** create `engine/src/provider/presets.rs`, `engine/src/provider/retry.rs`; change `anthropic.rs`, `openai.rs`.

**Interface**

```rust
pub struct Preset { pub id: &'static str, pub name: &'static str, pub kind: ProviderKind,
                    pub base_url: &'static str, pub needs_key: bool, pub key_page: Option<&'static str> }
pub fn presets() -> &'static [Preset];
pub fn build(provider: &store::Provider, keys: &dyn KeyStore) -> Result<Box<dyn Provider>, Error>;
// ModelInfo { id, name, context_window } is in provider/mod.rs since 2.1.
pub async fn with_retry(provider: &dyn Provider, request: &Request, on_text: &mut (dyn FnMut(&str) + Send),
                        on_restart: &mut (dyn FnMut() + Send)) -> Result<Reply, ProviderError>;
```

**Tests first,** with paused Tokio time
- [x] `waits_follow_the_specified_series`; `retry_after_is_respected_up_to_60_seconds`.
- [x] `auth_and_credit_are_not_retried`; `the_sixth_failure_is_returned`.
- [x] `text_from_a_failed_try_is_withdrawn`: `on_restart` is called before new text.
- [x] `a_server_without_a_model_list_still_works`: a 404 on the list lets the user type a name.
- [x] `a_missing_key_is_provider_auth`, without any request. `build` asks for the key with the provider's address (`KeyStore::get`), so a key saved for another address counts as missing.

**Check:** by hand, a wrong key gives "refused the key", and an unplugged network gives "not answering".

## 2.5 Prices

**Files:** create `engine/src/provider/prices.json`, `engine/src/provider/prices.rs`.

**Interface:** `pub fn cost_microusd(kind: ProviderKind, base_url: &Url, model: &str, usage: &Usage) -> Option<i64>;`

**Tests first**
- [x] `cost_counts_each_kind_of_token`: a worked example with cached tokens, checked by hand in a comment.
- [x] `an_unknown_model_has_no_cost`; `a_custom_address_has_no_cost`, even when the model's name is known.
- [x] `a_local_provider_costs_zero`.
- [x] `cost_is_rounded_up`; `large_counts_do_not_overflow`.
- [x] `every_entry_has_a_source_and_date`.

**Build**
- [x] The file holds prices per million tokens, the page they came from and the date. Models match by exact ID or a listed prefix. Take prices from the providers' pages now, not from memory.

**Check:** compare the cost of one real task with the provider's own usage page and record both.

## Finished when

- [ ] The `ask` example works by hand with Anthropic, one other hosted provider and Ollama. Record the date here.
- [ ] `cargo test --workspace` passes with the network turned off.
