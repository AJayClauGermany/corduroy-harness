//! oi-kit's providers as the harness's: converting messages, tools and usage at the
//! boundary, so that nothing past it depends on oi-kit's shapes.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use corduroy_harness::core::{
    AUDIO, Content, IMAGE, Message, PDF, Part, Role, TEXT, ToolCall, ToolSpec, VIDEO,
};
use corduroy_harness::{
    Asking, CallPiece, ModelInfo, ModelReply, ModelRequest, Piece, Provider, ProviderError,
    ProviderErrorKind, Reports, Retry, StopReason, Usage,
};
use futures_core::Stream;
use oi_kit_provider_types::base::{MessageStream, Provider as OiKitProvider, collect_stream};
use oi_kit_provider_types::canonical::Modality;
use oi_kit_provider_types::canonical::maybe_get_canonical_model;
use oi_kit_provider_types::conversation::message::{
    Message as OiKitMessage, MessageContent, ToolRequest,
};
use oi_kit_provider_types::conversation::token_usage::ProviderUsage;
use oi_kit_provider_types::errors::ProviderError as OiKitError;
use oi_kit_provider_types::formats::openai::is_openai_responses_model;
use oi_kit_provider_types::model::ModelConfig;
use oi_kit_provider_types::retry::should_retry;
use oi_kit_provider_types::thinking::ThinkingEffort;
use oi_kit_providers::openai::OPEN_AI_DEFAULT_BASE_PATH;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, JsonObject, Tool};
use serde_json::Value;

use crate::Thinking;
use crate::heard::{ClientRetry, Heard};

/// What every request to a provider asks for, from its [`ProviderSpec`](crate::ProviderSpec).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    /// oi-kit's id for the provider, under which its model catalog lists the provider's
    /// models.
    pub(crate) provider: String,
    /// For a provider speaking `OpenAI`'s protocol, the path its requests go to, as oi-kit
    /// derives it from the base URL. It decides, with the model, which of the two APIs a
    /// request is for (see [`Settings::responses`]).
    pub(crate) openai_path: Option<String>,
    /// The header a request says its session in, if the API is to be told.
    pub(crate) session_header: Option<String>,
    pub(crate) max_tokens: Option<u32>,
    pub(crate) temperature: Option<f32>,
    pub(crate) thinking: Option<Thinking>,
    /// How long one attempt at a request may take in all, streamed or not.
    pub(crate) timeout: Duration,
    /// What the host states about models of this provider, by the provider's name for each.
    pub(crate) stated: BTreeMap<String, ModelInfo>,
}

/// The most an answer may take from a model nobody has described.
const UNKNOWN_MAX_TOKENS: u64 = 4096;

/// The least a default taken from a model's stated context allows an answer.
const LEAST_MAX_TOKENS: u64 = 1024;

impl Settings {
    /// The most `model` may write in one answer where the provider's entry sets no
    /// `max_tokens`: what the host states it may write, else what oi-kit's catalog says,
    /// else a quarter of the context the host states (and at least
    /// [`LEAST_MAX_TOKENS`]), else [`UNKNOWN_MAX_TOKENS`]. There is always one, so a model
    /// served on this machine is not left to write until its context is full.
    fn default_max_tokens(&self, model: &str) -> i32 {
        let stated = self.stated.get(model);
        let tokens = |tokens: u64| i32::try_from(tokens).unwrap_or(i32::MAX);
        stated
            .and_then(|stated| stated.output_tokens)
            .map(tokens)
            .or_else(|| catalog_max_tokens(&self.provider, model))
            .or_else(|| {
                let context = stated.and_then(|stated| stated.context_tokens)?;
                Some(tokens((context / 4).max(LEAST_MAX_TOKENS)))
            })
            .unwrap_or_else(|| tokens(UNKNOWN_MAX_TOKENS))
    }

    /// The configuration oi-kit is asked to answer `model` with.
    fn model_config(&self, model: &str) -> ModelConfig {
        let mut config = ModelConfig::new(model)
            .with_max_tokens(
                self.max_tokens
                    .and_then(|tokens| i32::try_from(tokens).ok()),
            )
            .with_default_max_tokens(Some(self.default_max_tokens(model)))
            .with_temperature(self.temperature);
        // What the host states the model takes decides whether it is sent a picture: the
        // catalog knows nothing of a model served on this machine, and a picture for a
        // model taken not to see is replaced by a line saying it was left out.
        if let Some(sees) = self
            .stated
            .get(model)
            .and_then(|stated| stated.takes(IMAGE))
        {
            config = config.with_vision_support(sees);
        }
        if let Some(thinking) = self.thinking {
            let effort = match thinking {
                Thinking::Off => ThinkingEffort::Off,
                Thinking::Low => ThinkingEffort::Low,
                Thinking::Medium => ThinkingEffort::Medium,
                Thinking::High => ThinkingEffort::High,
                Thinking::Max => ThinkingEffort::Max,
            };
            config = config.with_thinking_effort(effort);
            // Asked for by name, so the model is taken to be one that thinks, whether or not
            // the catalog knows it.
            if thinking != Thinking::Off {
                config.reasoning = Some(true);
            }
        }
        config
    }
}

impl Settings {
    /// The header `request` says its session in, where the entry names one and the request is
    /// made for a session. A name no header can carry (a log from before session ids had a
    /// grammar may hold one) is left out, and does not fail the request.
    fn session_of(&self, request: &ModelRequest) -> Option<HashMap<String, String>> {
        let header = self.session_header.as_ref()?;
        let session = request.session.as_ref()?.as_str();
        session
            .bytes()
            .all(|byte| byte.is_ascii_graphic())
            .then(|| HashMap::from([(header.clone(), session.to_owned())]))
    }

    /// What a request for `model` is sent with, for whoever records the request: the limit
    /// on its answer as the request carries it (none, for a request to the Responses API
    /// whose entry sets none), the temperature and thinking the entry sets, and the time
    /// one attempt has.
    fn said(&self, model: &str) -> Asking {
        let limit = if self.responses(model) {
            self.max_tokens.map(u64::from)
        } else {
            let default = u64::try_from(self.default_max_tokens(model)).ok();
            self.max_tokens.map(u64::from).or(default)
        };
        let mut said = Asking::new().timeout(self.timeout);
        if let Some(limit) = limit {
            said = said.max_tokens(limit);
        }
        if let Some(temperature) = self.temperature {
            said = said.temperature(temperature);
        }
        if let Some(thinking) = self.thinking {
            said = said.thinking(match thinking {
                Thinking::Off => "off",
                Thinking::Low => "low",
                Thinking::Medium => "medium",
                Thinking::High => "high",
                Thinking::Max => "max",
            });
        }
        said
    }

    /// Whether a request for `model` goes to the Responses API, by oi-kit's own rule: a path
    /// that names an API decides, and the standard chat-completions path leaves it to the
    /// model's name.
    fn responses(&self, model: &str) -> bool {
        let Some(path) = &self.openai_path else {
            return false;
        };
        let path = path.trim_matches('/').to_ascii_lowercase();
        if path != OPEN_AI_DEFAULT_BASE_PATH {
            if path.ends_with("responses") || path.contains("/responses") {
                return true;
            }
            if path.contains("chat/completions") {
                return false;
            }
        }
        is_openai_responses_model(model)
    }

    /// The configuration and the system prompt oi-kit is given to ask `model`.
    ///
    /// A request to the Responses API is not asked the way oi-kit would by default, which
    /// is a `system` message at the head of the input and always a `max_output_tokens`: an
    /// account paying through a `ChatGPT` plan is refused a request holding either. The
    /// system prompt goes as `instructions`, the API's own field for it, and a limit only
    /// where the provider's entry states one; without one the model's own limit applies,
    /// which is what the default asked for.
    fn asking<'system>(&self, model: &str, system: &'system str) -> (ModelConfig, &'system str) {
        let config = self.model_config(model);
        if !self.responses(model) {
            return (config, system);
        }
        let mut config = config.with_max_tokens(
            self.max_tokens
                .and_then(|tokens| i32::try_from(tokens).ok()),
        );
        if !system.is_empty() {
            config = config.with_merged_request_params(HashMap::from([(
                "instructions".to_owned(),
                Value::String(system.to_owned()),
            )]));
        }
        (config, "")
    }
}

/// The most `model` of `provider` may write in one answer, as oi-kit's model catalog has it.
fn catalog_max_tokens(provider: &str, model: &str) -> Option<i32> {
    let limit = maybe_get_canonical_model(provider, model)?.limit;
    limit
        .output
        .filter(|&output| output < limit.context)
        .and_then(|output| i32::try_from(output).ok())
}

/// Makes the oi-kit provider, or says why it cannot be made.
pub(crate) type Make = Box<dyn Fn() -> Result<Arc<dyn OiKitProvider>, String> + Send + Sync>;

/// The oi-kit provider behind an [`Adapted`]: made already, or made when first asked.
pub(crate) enum Source {
    /// Made when the provider was built.
    Built(Arc<dyn OiKitProvider>),
    /// Not made yet: its HTTP client could not be set up when the provider was built, which
    /// is tried again at each request until it can.
    Later {
        /// Makes it.
        make: Make,
        /// The provider, once made.
        made: OnceLock<Arc<dyn OiKitProvider>>,
    },
}

impl Source {
    /// A provider to be made by `make` when first asked.
    pub(crate) fn later(make: Make) -> Self {
        Self::Later {
            make,
            made: OnceLock::new(),
        }
    }

    /// The provider, made now if it was not.
    fn get(&self) -> Result<&Arc<dyn OiKitProvider>, ProviderError> {
        match self {
            Self::Built(provider) => Ok(provider),
            Self::Later { make, made } => {
                if let Some(provider) = made.get() {
                    return Ok(provider);
                }
                let provider = make().map_err(ProviderError::new)?;
                Ok(made.get_or_init(|| provider))
            }
        }
    }
}

/// An oi-kit provider, speaking the harness's messages.
pub(crate) struct Adapted {
    provider: Source,
    settings: Settings,
}

impl Adapted {
    /// `provider`, asked with `settings`.
    pub(crate) const fn new(provider: Source, settings: Settings) -> Self {
        Self { provider, settings }
    }
}

/// Who retried, where oi-kit's own HTTP client made a request again inside one attempt of
/// the provider's: see [`Retry::by`].
pub const BY_CLIENT: &str = "client";

/// Where an attempt at a request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// While the request was sent: the part oi-kit's client tries again by itself.
    Sending,
    /// While the answer was read.
    Reading,
}

/// A request as oi-kit takes it.
struct Asked<'request> {
    config: &'request ModelConfig,
    system: &'request str,
    messages: &'request [OiKitMessage],
    tools: &'request [Tool],
}

impl Adapted {
    /// The answer oi-kit gives to a request, tried again as its policy says.
    async fn answer(
        &self,
        asked: &Asked<'_>,
        reports: &dyn Reports,
    ) -> Result<(OiKitMessage, ProviderUsage), ProviderError> {
        let provider = self.provider.get()?;
        let bound = self.settings.timeout;
        // The answer is read as oi-kit's stream of it, each piece told as it comes, whether
        // or not the provider's API streams: one that does not gives the whole as one piece.
        // Each attempt has the whole of the bound, whether its answer is streamed or not:
        // oi-kit bounds only the gap between two pieces of a stream, which a model that
        // never stops writing never exceeds. An attempt that runs out is dropped, which
        // closes its connection, and is not tried again.
        //
        // A request is made again by one layer. oi-kit's client tries a refused request
        // again by itself, inside the call that sends it; each such retry is heard and told
        // (`BY_CLIENT`), and a failure it gave up on is not tried again here. What the
        // client does not retry (an answer that breaks off while it is read, or a provider
        // whose client retries nothing) is tried again here, by the same policy (oi-kit's
        // `should_retry` and its delays), and told as the provider's own. The retries of
        // both count against the policy's one limit. A retry is told before the next
        // attempt writes anything, so whoever heard pieces of the failed one knows they are
        // void.
        let policy = provider.retry_config();
        let mut retries: usize = 0;
        loop {
            let before = retries;
            let attempt = async {
                let stream = provider
                    .stream(asked.config, asked.system, asked.messages, asked.tools)
                    .await
                    .map_err(|error| (Phase::Sending, error))?;
                read(stream, reports)
                    .await
                    .map_err(|error| (Phase::Reading, error))
            };
            let mut heard: usize = 0;
            let listened = Heard::new(attempt, |retry: ClientRetry| {
                heard += 1;
                let delay = retry
                    .asked
                    .unwrap_or_else(|| policy.delay_for_attempt(retry.attempt));
                let attempt = u32::try_from(before + heard).unwrap_or(u32::MAX);
                reports.retry(&Retry::new(attempt, retry.error, delay).by(BY_CLIENT));
            });
            let (phase, error, by_client) = match tokio::time::timeout(bound, listened).await {
                Ok((Ok(answer), _)) => return Ok(answer),
                Ok((Err((phase, error)), by_client)) => (phase, error, by_client),
                Err(_elapsed) => {
                    return Err(ProviderError::new(format!(
                        "the model had not finished answering after {} seconds (the \
                         provider's timeout_seconds)",
                        bound.as_secs()
                    ))
                    .of(ProviderErrorKind::Timeout));
                }
            };
            retries += by_client;
            let said = ProviderError::new(error.to_string()).of(kind_of_error(&error));
            // The client made this request again and still failed: it is not made again.
            let given_up = phase == Phase::Sending && by_client > 0;
            if given_up || !should_retry(&error, &policy) || retries >= policy.max_retries() {
                return Err(said);
            }
            retries += 1;
            // The provider's own word on how long to wait comes first.
            let delay = match &error {
                OiKitError::RateLimitExceeded {
                    retry_delay: Some(delay),
                    ..
                } => *delay,
                _ => policy.delay_for_attempt(retries),
            };
            let attempt = u32::try_from(retries).unwrap_or(u32::MAX);
            reports.retry(&Retry::new(attempt, said, delay));
            tokio::time::sleep(delay).await;
        }
    }
}

#[async_trait]
impl Provider for Adapted {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.complete_reporting(request, &()).await
    }

    async fn complete_reporting(
        &self,
        request: &ModelRequest,
        reports: &dyn Reports,
    ) -> Result<ModelReply, ProviderError> {
        let (config, system) = self.settings.asking(&request.model, &request.system);
        let config = config.with_request_headers(self.settings.session_of(request));
        let messages: Vec<OiKitMessage> = request
            .messages
            .iter()
            .flat_map(results_first)
            .map(|message| to_oi_kit(&message))
            .collect();
        let tools = request
            .tools
            .iter()
            .map(tool_of)
            .collect::<Result<Vec<Tool>, ProviderError>>()?;
        let (message, usage) = self
            .answer(
                &Asked {
                    config: &config,
                    system,
                    messages: &messages,
                    tools: &tools,
                },
                reports,
            )
            .await?;
        if let Some(error) = message.error() {
            return Err(ProviderError::new(error.message.clone()));
        }
        let reply = ModelReply::new(from_oi_kit(&message), usage_of(&usage.usage));
        Ok(match usage.finish_reasons.as_deref().and_then(stop_of) {
            Some(stop) => reply.stopped(stop),
            None => reply,
        })
    }

    fn describe(&self, model: &str) -> ModelInfo {
        describe(&self.settings.provider, model)
    }

    fn asking(&self, model: &str) -> Asking {
        self.settings.said(model)
    }
}

/// One piece of an answer as oi-kit streams it: more of the message, what it has cost so
/// far, or both.
type Chunk = Result<(Option<OiKitMessage>, Option<ProviderUsage>), OiKitError>;

/// Pieces of an answer already read, handed to oi-kit again to be put together as it
/// puts any stream together.
struct Replay(VecDeque<Chunk>);

impl Stream for Replay {
    type Item = Chunk;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Chunk>> {
        Poll::Ready(self.0.pop_front())
    }
}

/// The answer oi-kit streams, each piece told to `reports` as it comes, and the whole put
/// together by oi-kit's own rule.
async fn read(
    mut stream: MessageStream,
    reports: &dyn Reports,
) -> Result<(OiKitMessage, ProviderUsage), OiKitError> {
    let mut read = VecDeque::new();
    while let Some(chunk) = poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let (message, usage) = chunk?;
        for piece in message.iter().flat_map(pieces_in) {
            reports.piece(&piece);
        }
        if let Some(usage) = &usage {
            reports.piece(&Piece::Usage(usage_of(&usage.usage)));
        }
        read.push_back(Ok((message, usage)));
    }
    collect_stream(Box::pin(Replay(read))).await
}

/// What a piece of oi-kit's stream says the model wrote: text and thinking as they come,
/// and a tool call once oi-kit has the whole of it.
fn pieces_in(message: &OiKitMessage) -> Vec<Piece> {
    message
        .content
        .iter()
        .filter_map(|content| match content {
            MessageContent::Text(text) => Some(Piece::Text(text.text.clone())),
            MessageContent::Thinking(thinking) => Some(Piece::Thinking(thinking.thinking.clone())),
            MessageContent::ToolRequest(request) => {
                let call = call_of(request);
                Some(Piece::Call(CallPiece::new(call.id, call.name, call.input)))
            }
            _ => None,
        })
        .filter(
            |piece| !matches!(piece, Piece::Text(text) | Piece::Thinking(text) if text.is_empty()),
        )
        .collect()
}

/// Which sort of failure oi-kit says `error` was.
const fn kind_of_error(error: &OiKitError) -> ProviderErrorKind {
    match error {
        OiKitError::ContextLengthExceeded(_) => ProviderErrorKind::ContextOverflow,
        OiKitError::RateLimitExceeded { .. } => ProviderErrorKind::RateLimit,
        OiKitError::Authentication(_) | OiKitError::NotConfigured => ProviderErrorKind::Auth,
        OiKitError::NetworkError(_) => ProviderErrorKind::Unreachable,
        _ => ProviderErrorKind::Other,
    }
}

/// What oi-kit's model catalog says about `model` of `provider`: nothing, for a model it
/// does not list, as for one served on this machine.
fn describe(provider: &str, model: &str) -> ModelInfo {
    let Some(known) = maybe_get_canonical_model(provider, model) else {
        return ModelInfo::unknown();
    };
    let tokens = |count: usize| u64::try_from(count).ok().filter(|&count| count > 0);
    let mut info = ModelInfo::unknown().with_tools(known.tool_call);
    info.context_tokens = tokens(known.limit.context);
    info.output_tokens = known.limit.output.and_then(tokens);
    // What the catalogue lists, in its own words for the kinds, which are ours too. A model
    // it lists with no kinds at all says nothing about them.
    let kinds = |listed: &[Modality]| {
        (!listed.is_empty()).then(|| {
            listed
                .iter()
                .map(|kind| kind_of(*kind).to_owned())
                .collect()
        })
    };
    info.takes = kinds(&known.modalities.input);
    info.returns = kinds(&known.modalities.output);
    info
}

/// The name of a kind of content oi-kit's catalogue lists.
const fn kind_of(kind: Modality) -> &'static str {
    match kind {
        Modality::Text => TEXT,
        Modality::Image => IMAGE,
        Modality::Audio => AUDIO,
        Modality::Video => VIDEO,
        Modality::Pdf => PDF,
    }
}

/// Why the model stopped, from the reasons a provider's API gave, each in that API's own
/// words. The first one known decides; a word no API here uses says nothing.
fn stop_of(reasons: &[String]) -> Option<StopReason> {
    reasons
        .iter()
        .find_map(|reason| match reason.to_ascii_lowercase().as_str() {
            "stop" | "end_turn" | "stop_sequence" | "completed" => Some(StopReason::Finished),
            "length" | "max_tokens" | "max_output_tokens" | "incomplete" => Some(StopReason::Limit),
            "tool_use" | "tool_calls" | "function_call" => Some(StopReason::ToolCalls),
            "refusal" | "content_filter" | "safety" => Some(StopReason::Refused),
            _ => None,
        })
}

/// What oi-kit says a request cost, as the harness counts it.
fn usage_of(usage: &oi_kit_provider_types::conversation::token_usage::Usage) -> Usage {
    let count = |tokens: Option<i64>| tokens.and_then(|tokens| u64::try_from(tokens).ok());
    Usage::new(count(usage.input_tokens), count(usage.output_tokens)).with_cache(
        count(usage.cache_read_input_tokens),
        count(usage.cache_write_input_tokens),
    )
}

/// `spec` as the tool an oi-kit provider offers the model.
fn tool_of(spec: &ToolSpec) -> Result<Tool, ProviderError> {
    let mut schema: JsonObject = serde_json::from_str(&spec.input_schema).map_err(|error| {
        ProviderError::new(format!(
            "tool `{}` has an invalid input schema: {error}",
            spec.name
        ))
    })?;
    schema.values_mut().for_each(say_what_is_open);
    Ok(Tool::new(
        spec.name.clone(),
        spec.description.clone(),
        Arc::new(schema),
    ))
}

/// Say of each object in `schema` that says nothing of its keys that it may have any.
///
/// oi-kit gives an object schema without `properties` an empty one before it sends it. JSON
/// Schema means the same by both, and llama.cpp does not: it holds a model to `{}`, so a
/// tool that takes an object of any shape could never be given one.
fn say_what_is_open(schema: &mut Value) {
    match schema {
        Value::Object(node) => {
            let object = node.get("type").and_then(Value::as_str) == Some("object");
            if object
                && !["properties", "additionalProperties", "patternProperties"]
                    .iter()
                    .any(|key| node.contains_key(*key))
            {
                node.insert("additionalProperties".to_owned(), Value::Bool(true));
            }
            node.values_mut().for_each(say_what_is_open);
        }
        Value::Array(nodes) => nodes.iter_mut().for_each(say_what_is_open),
        _ => {}
    }
}

/// `message` as the messages it is sent as: the results of tool calls in one, and what the
/// person said beside them in another that follows it.
///
/// The conversation puts what a person says after a step's results (a steered message, or
/// the first after a stop) in one message with them. oi-kit writes a message's text before
/// its results where the API has a message for each, which parts a call from its result and
/// leaves the results as the last thing the model reads: it then goes on as if nobody had
/// spoken.
fn results_first(message: &Message) -> Vec<Message> {
    let (results, said): (Vec<Part>, Vec<Part>) = message
        .parts
        .iter()
        .cloned()
        .partition(|part| matches!(part, Part::ToolResult(_)));
    if results.is_empty() || said.is_empty() {
        return vec![message.clone()];
    }
    [results, said]
        .into_iter()
        .map(|parts| {
            let mut apart = message.clone();
            apart.parts = parts;
            apart
        })
        .collect()
}

/// The harness's `message` as oi-kit's.
fn to_oi_kit(message: &Message) -> OiKitMessage {
    let start = match message.role {
        Role::User => OiKitMessage::user(),
        Role::Assistant => OiKitMessage::assistant(),
    };
    message
        .parts
        .iter()
        .fold(start, |converted, part| match part {
            Part::Text(text) => converted.with_text(text),
            Part::Image { mime_type, data } => converted.with_image(BASE64.encode(data), mime_type),
            Part::Thinking { text, signature } => {
                converted.with_thinking(text, signature.clone().unwrap_or_default())
            }
            Part::ToolCall(call) => {
                let mut request = CallToolRequestParams::new(call.name.clone());
                if let Ok(Value::Object(arguments)) = serde_json::from_str::<Value>(&call.input) {
                    request = request.with_arguments(arguments);
                }
                converted.with_tool_request(call.id.clone(), Ok(request))
            }
            Part::ToolResult(result) => {
                let blocks: Vec<ContentBlock> = result
                    .output
                    .content()
                    .iter()
                    .map(|block| match block {
                        Content::Image { mime_type, data } => {
                            ContentBlock::image(BASE64.encode(data), mime_type)
                        }
                        text => ContentBlock::text(text.to_string()),
                    })
                    .collect();
                let answer = if result.ok {
                    CallToolResult::success(blocks)
                } else {
                    CallToolResult::error(blocks)
                };
                converted.with_tool_response(result.id.clone(), Ok(answer))
            }
            // A kind of part a later harness has; the model is not shown it.
            _ => converted,
        })
}

/// oi-kit's `message`, a model's answer, as the harness's.
fn from_oi_kit(message: &OiKitMessage) -> Message {
    let mut converted = Message::assistant();
    for content in &message.content {
        let part = match content {
            MessageContent::Text(text) => Part::Text(text.text.clone()),
            MessageContent::Image(image) => match BASE64.decode(&image.data) {
                Ok(data) => Part::Image {
                    mime_type: image.mime_type.clone(),
                    data,
                },
                Err(_) => continue,
            },
            MessageContent::Thinking(thinking) => Part::Thinking {
                text: thinking.thinking.clone(),
                signature: Some(thinking.signature.clone()).filter(|text| !text.is_empty()),
            },
            MessageContent::ToolRequest(request) => Part::ToolCall(call_of(request)),
            _ => continue,
        };
        converted = converted.with(part);
    }
    converted
}

/// The tool call a model's request is. One that could not be read is still a call, of a
/// tool no one has, so that it is answered and the model hears what was wrong.
fn call_of(request: &ToolRequest) -> ToolCall {
    match &request.tool_call {
        Ok(call) => {
            let input = call.arguments.clone().map_or_else(
                || "{}".to_owned(),
                |arguments| Value::Object(arguments).to_string(),
            );
            ToolCall::new(request.id.clone(), call.name.to_string(), input)
        }
        Err(error) => ToolCall::new(
            request.id.clone(),
            format!("<malformed: {}>", error.message),
            "{}",
        ),
    }
}

/// `message` sent to an oi-kit provider and read back as a model's answer would be.
#[cfg(test)]
fn round_trip(message: &Message) -> Message {
    let mut back = from_oi_kit(&to_oi_kit(message));
    back.role = message.role;
    back
}

#[cfg(test)]
mod tests {
    use corduroy_harness::core::{ToolOutput, ToolResult};

    use super::*;

    #[test]
    fn what_a_model_says_survives_the_boundary() {
        let said = Message::assistant()
            .with(Part::Thinking {
                text: "plan".into(),
                signature: Some("sig".into()),
            })
            .text("I'll look.")
            .call(ToolCall::new("c1", "read", r#"{"path":"a.txt"}"#));

        assert_eq!(round_trip(&said), said);
    }

    #[test]
    fn tool_results_go_to_the_model_with_their_images() {
        let output = ToolOutput::new(vec![
            Content::text("a chart"),
            Content::image("image/png", vec![1, 2, 3]),
        ]);
        let results = Message::user()
            .result(ToolResult::new("c1", true, output))
            .result(ToolResult::failed("c2", "no such file"));

        let sent = to_oi_kit(&results);

        let responses: Vec<&CallToolResult> = sent
            .content
            .iter()
            .filter_map(|content| match content {
                MessageContent::ToolResponse(response) => response.tool_result.as_ref().ok(),
                _ => None,
            })
            .collect();
        assert_eq!(responses.len(), 2);
        assert_eq!(
            responses[0].content,
            [
                ContentBlock::text("a chart"),
                ContentBlock::image("AQID", "image/png")
            ]
        );
        assert_eq!(responses[1].is_error, Some(true));
    }

    fn settings(provider: &str) -> Settings {
        Settings {
            provider: provider.to_owned(),
            openai_path: None,
            session_header: None,
            max_tokens: None,
            temperature: None,
            thinking: None,
            timeout: Duration::from_secs(600),
            stated: BTreeMap::new(),
        }
    }

    #[test]
    fn a_known_model_may_write_as_much_as_the_catalog_says() {
        let known = settings("anthropic").model_config("claude-sonnet-4-5");
        let limit = catalog_max_tokens("anthropic", "claude-sonnet-4-5").unwrap();
        assert!(limit > 4096, "{limit}");
        assert_eq!(known.max_tokens, Some(limit));
    }

    #[test]
    fn a_model_is_sent_pictures_where_the_host_states_it_takes_them() {
        let stating = |takes: &[&str]| Settings {
            stated: BTreeMap::from([(
                "local".to_owned(),
                ModelInfo::unknown().taking(takes.iter().copied()),
            )]),
            ..settings("openai_compatible")
        };
        let sees = |settings: &Settings| settings.model_config("local").supports_vision;

        // Nothing stated leaves it to what the library knows of the model.
        assert_eq!(sees(&settings("openai_compatible")), None);
        assert_eq!(sees(&stating(&["text", "image"])), Some(true));
        assert_eq!(sees(&stating(&["text"])), Some(false));
    }

    #[test]
    fn an_unknown_model_is_given_a_limit_all_the_same() {
        let stating = |info: ModelInfo| Settings {
            stated: BTreeMap::from([("local".to_owned(), info)]),
            ..settings("openai_compatible")
        };
        let limit = |settings: &Settings, model: &str| settings.model_config(model).max_tokens;
        assert_eq!(limit(&settings("openai_compatible"), "local"), Some(4096));

        // A quarter of the context the agent file states, and never a sliver.
        let mut info = ModelInfo::unknown();
        info.context_tokens = Some(32_768);
        assert_eq!(limit(&stating(info.clone()), "local"), Some(8192));
        assert_eq!(limit(&stating(info.clone()), "another"), Some(4096));
        info.context_tokens = Some(2048);
        assert_eq!(limit(&stating(info.clone()), "local"), Some(1024));

        // What the file says the model may write is the limit, the catalog's or not.
        info.output_tokens = Some(3000);
        assert_eq!(limit(&stating(info.clone()), "local"), Some(3000));
        let known = Settings {
            stated: BTreeMap::from([("claude-sonnet-4-5".to_owned(), info)]),
            ..settings("anthropic")
        };
        assert_eq!(limit(&known, "claude-sonnet-4-5"), Some(3000));
    }

    #[test]
    fn oi_kit_s_errors_are_told_apart() {
        let kind = |error: OiKitError| kind_of_error(&error);
        assert_eq!(
            kind(OiKitError::ContextLengthExceeded(String::new())),
            ProviderErrorKind::ContextOverflow
        );
        assert_eq!(
            kind(OiKitError::RateLimitExceeded {
                details: String::new(),
                retry_delay: None
            }),
            ProviderErrorKind::RateLimit
        );
        assert_eq!(
            kind(OiKitError::Authentication(String::new())),
            ProviderErrorKind::Auth
        );
        assert_eq!(
            kind(OiKitError::NetworkError(String::new())),
            ProviderErrorKind::Unreachable
        );
        assert_eq!(
            kind(OiKitError::ServerError(String::new())),
            ProviderErrorKind::Other
        );
    }

    fn openai(path: &str) -> Settings {
        Settings {
            openai_path: Some(path.to_owned()),
            ..settings("openai")
        }
    }

    #[test]
    fn the_path_and_then_the_model_say_which_api_a_request_is_for() {
        let standard = openai("v1/chat/completions");
        assert!(standard.responses("gpt-6-luna"));
        assert!(standard.responses("gpt-5.6-sol"));
        assert!(!standard.responses("gpt-4o"));
        assert!(openai("v1/responses").responses("local"));
        assert!(!openai("chat/completions").responses("gpt-6-luna"));
        assert!(!openai("api/v4/chat/completions").responses("gpt-6-luna"));
        // Another protocol has no Responses API, whatever the model is called.
        assert!(!settings("anthropic").responses("gpt-6-luna"));
    }

    #[test]
    fn a_responses_request_takes_the_system_prompt_as_instructions_and_no_default_limit() {
        let (config, system) = openai("v1/chat/completions").asking("gpt-6-luna", "Be brief.");
        assert_eq!(system, "");
        assert_eq!(config.request_params.unwrap()["instructions"], "Be brief.");
        assert_eq!(config.max_tokens, None);

        let stated = Settings {
            max_tokens: Some(1000),
            ..openai("v1/chat/completions")
        };
        let (config, _) = stated.asking("gpt-6-luna", "");
        assert_eq!(config.max_tokens, Some(1000));
        assert!(config.request_params.is_none());

        // A chat-completions request is asked as before.
        let (config, system) = openai("v1/chat/completions").asking("gpt-4o", "Be brief.");
        assert_eq!(system, "Be brief.");
        assert!(config.request_params.is_none());
        assert!(config.max_tokens.is_some());
    }

    #[test]
    fn the_agent_file_overrides_the_catalog() {
        let config = Settings {
            max_tokens: Some(1000),
            temperature: Some(0.2),
            thinking: Some(Thinking::High),
            ..settings("anthropic")
        }
        .model_config("claude-sonnet-4-5");
        assert_eq!(config.max_output_tokens(), 1000);
        assert_eq!(config.temperature, Some(0.2));
        assert_eq!(config.thinking_effort(), Some(ThinkingEffort::High));
        assert_eq!(config.reasoning, Some(true));

        let off = Settings {
            thinking: Some(Thinking::Off),
            ..settings("anthropic")
        }
        .model_config("claude-sonnet-4-5");
        assert_eq!(off.thinking_effort(), Some(ThinkingEffort::Off));
        assert_eq!(off.reasoning, None);
    }

    #[test]
    fn cached_tokens_are_counted() {
        let usage =
            oi_kit_provider_types::conversation::token_usage::Usage::new(Some(100), Some(20), None)
                .with_cache_tokens(Some(80), Some(10));
        let counted = usage_of(&usage);
        assert_eq!(counted.input_tokens, Some(100));
        assert_eq!(counted.output_tokens, Some(20));
        assert_eq!(counted.cache_read_tokens, Some(80));
        assert_eq!(counted.cache_write_tokens, Some(10));
    }

    #[test]
    fn a_known_model_describes_itself_and_an_unknown_one_says_nothing() {
        let known = describe("anthropic", "claude-sonnet-4-5");
        assert!(
            known
                .context_tokens
                .is_some_and(|context| context >= 200_000)
        );
        assert!(known.output_tokens.is_some_and(|output| output > 4096));
        assert_eq!(known.tools, Some(true));
        assert_eq!(known.takes(IMAGE), Some(true));
        assert_eq!(known.returns(TEXT), Some(true));
        assert_eq!(known.returns(AUDIO), Some(false));

        assert_eq!(describe("openai_compatible", "local"), ModelInfo::unknown());
    }

    #[test]
    fn each_api_s_word_for_why_the_model_stopped_is_understood() {
        let stop = |reason: &str| stop_of(&[reason.to_owned()]);
        assert_eq!(stop("end_turn"), Some(StopReason::Finished));
        assert_eq!(stop("STOP"), Some(StopReason::Finished));
        assert_eq!(stop("length"), Some(StopReason::Limit));
        assert_eq!(stop("MAX_TOKENS"), Some(StopReason::Limit));
        assert_eq!(stop("tool_use"), Some(StopReason::ToolCalls));
        assert_eq!(stop("content_filter"), Some(StopReason::Refused));
        assert_eq!(stop("something new"), None);
        assert_eq!(stop_of(&[]), None);
    }

    #[test]
    fn an_object_of_any_shape_is_said_to_be_open() {
        let spec = ToolSpec::new(
            "use",
            "",
            r#"{"type":"object","properties":{
                "input":{"type":"object"},
                "list":{"type":"array","items":{"type":"object"}},
                "held":{"type":"object","properties":{"a":{"type":"string"}}}
            }}"#,
        );
        let tool = tool_of(&spec).unwrap();
        let schema = Value::Object((*tool.input_schema).clone());
        let open = |at: &str| {
            schema
                .pointer(&format!("{at}/additionalProperties"))
                .cloned()
        };
        assert_eq!(open("/properties/input"), Some(Value::Bool(true)));
        assert_eq!(open("/properties/list/items"), Some(Value::Bool(true)));
        assert_eq!(open("/properties/held"), None);
        assert_eq!(open(""), None);
    }

    #[test]
    fn a_tool_with_a_broken_schema_is_named() {
        let spec = ToolSpec::new("broken", "", "not json");
        let error = tool_of(&spec).unwrap_err().to_string();
        assert!(
            error.contains("tool `broken` has an invalid input schema"),
            "{error}"
        );
    }
}
