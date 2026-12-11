//! What an extension reaches through the same checks an add-on's calls pass.
//!
//! An extension is trusted and may call the registries directly (`Tools::call`,
//! `Services::call`, `Models::complete`): nothing then asks the gates or records the call.
//! The add-on host does both for an add-on's calls. [`Reach`] gives an extension the same,
//! so that what a plugin made of other plugins leaves the same record whichever tier it is
//! in:
//!
//! | Call | Asked of the gates | Recorded |
//! | --- | --- | --- |
//! | [`call_tool`](Reached::call_tool) | at `tool/call`, with `caller` `plugin:<name>`; an ask is a denial, since the call cannot wait for a person | `tool/call`, `gate/decision`, `tool/result` |
//! | [`call_service`](Reached::call_service) | no: a service is held by the provider's own policy | `service/call`, without the payload or the answer |
//! | [`complete`](Reached::complete) | no: a model is held by a fixed scope | `llm/request`, `llm/response` |
//!
//! The records have the topics and payloads the add-on host writes for the same calls, with
//! the extension as their source, and carry the session the thread serves. A tool reached
//! here is a call inside the one the thread serves ([`call::nested`]): it cannot make that
//! call wait.
//!
//! [`Reach`] is provided to extensions by name ([`REACH`]); each takes a handle under its own
//! name with [`Reach::for_plugin`]. Calling a registry directly is still possible, and
//! records nothing: that is for the host and for what is not a plugin's call.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use core::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use corduroy_core::call;
use corduroy_core::{
    CallError, Content, Draft, EventStream, Failure, Gates, LogError, ModelError, ModelReply,
    ModelRequest, Models, Role, SERVICE_CALL, Services, Source, TOOL_CALL, ToolError, ToolOutput,
    Tools, Verdict,
};
use serde_json::{Value, json};

/// Name under which the harness provides [`Reach`] to extensions.
pub const REACH: &str = "reach";

/// The registries an extension reaches through the checks of an add-on's calls. See [the
/// module](self).
#[derive(Debug)]
pub struct Reach {
    events: Arc<EventStream>,
    tools: Arc<Tools>,
    gates: Arc<Gates>,
    services: Arc<Services>,
    models: Arc<Models>,
}

impl Reach {
    /// What reaches these registries, recording to `events`.
    #[must_use]
    pub fn new(
        events: &Arc<EventStream>,
        tools: &Arc<Tools>,
        gates: &Arc<Gates>,
        services: &Arc<Services>,
        models: &Arc<Models>,
    ) -> Self {
        Self {
            events: Arc::clone(events),
            tools: Arc::clone(tools),
            gates: Arc::clone(gates),
            services: Arc::clone(services),
            models: Arc::clone(models),
        }
    }

    /// A handle for the plugin `plugin`, which its calls are recorded under and the gates are
    /// told is the caller. An extension passes its own name ([`Context::name`]).
    ///
    /// [`Context::name`]: corduroy_core::Context::name
    #[must_use]
    pub fn for_plugin(self: &Arc<Self>, plugin: impl Into<String>) -> Reached {
        Reached {
            reach: Arc::clone(self),
            plugin: plugin.into(),
            calls: AtomicU32::new(0),
        }
    }
}

/// One plugin's way through [`Reach`]: each call is checked and recorded under its name.
#[derive(Debug)]
pub struct Reached {
    reach: Arc<Reach>,
    plugin: String,
    /// How many tool calls it has made, which numbers the next.
    calls: AtomicU32,
}

impl Reached {
    /// The plugin the calls are made for.
    #[must_use]
    pub fn plugin(&self) -> &str {
        &self.plugin
    }

    /// Call the tool `name` with `input`, as an add-on's `tools.call` does: recorded as
    /// `tool/call`, asked of the gates at `tool/call`, and recorded as `tool/result`.
    ///
    /// # Errors
    ///
    /// [`ToolError::Denied`] if a gate denied the call or asked a person, which this call
    /// cannot wait for; [`ToolError::UnknownTool`] or [`ToolError::InvalidInput`] if there
    /// is no such tool or `input` is not JSON; whatever the tool returned; or
    /// [`ToolError::Failed`] if the record could not be stored.
    pub fn call_tool(&self, name: &str, input: &str) -> Result<ToolOutput, ToolError> {
        let tool = self
            .reach
            .tools
            .get(name)
            .ok_or_else(|| ToolError::UnknownTool(name.to_owned()))?;
        let arguments: Value = serde_json::from_str(input)
            .map_err(|error| ToolError::InvalidInput(error.to_string()))?;
        let number = self.calls.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        let id = format!("plugin:{}:{number}", self.plugin);
        self.record(
            Source::Plugin(self.plugin.clone()),
            "tool/call",
            &json!({"id": id, "tool": name, "input": arguments}),
        )
        .map_err(unrecorded)?;
        if let Some(refusal) = self.gate(&id, name, &arguments, tool.spec().read_only)? {
            let said = ToolOutput::text(&*refusal);
            let result = result_payload(&id, name, Some(Failure::Refused), &said);
            self.record(Source::Plugin(self.plugin.clone()), "tool/result", &result)
                .map_err(unrecorded)?;
            return Err(ToolError::Denied(refusal));
        }
        let outcome = call::nested(|| tool.call(input));
        let result = match &outcome {
            Ok(output) => result_payload(&id, name, None, output),
            Err(error) => result_payload(
                &id,
                name,
                Some(error.failure()),
                &ToolOutput::text(error.to_string()),
            ),
        };
        self.record(Source::Plugin(self.plugin.clone()), "tool/result", &result)
            .map_err(unrecorded)?;
        outcome
    }

    /// Call `method` of the service `service` with `payload`, as the plugin, and record that
    /// it was called and whether it answered ([`SERVICE_CALL`]).
    ///
    /// # Errors
    ///
    /// Whatever the service returned, or [`CallError::Failed`] if the record could not be
    /// stored.
    pub fn call_service(
        &self,
        service: &str,
        method: &str,
        payload: &str,
    ) -> Result<String, CallError> {
        let answer = self
            .reach
            .services
            .call(&self.plugin, service, method, payload);
        let mut recorded = json!({"service": service, "method": method, "ok": answer.is_ok()});
        if let (Err(error), Some(fields)) = (&answer, recorded.as_object_mut()) {
            fields.insert("error".to_owned(), json!(error.to_string()));
        }
        self.record(Source::Plugin(self.plugin.clone()), SERVICE_CALL, &recorded)
            .map_err(|error| CallError::Failed(error.to_string()))?;
        answer
    }

    /// Ask the model `request` names (`<provider>/<model>`), waiting at most `timeout`, as an
    /// add-on's `llm` does: recorded as `llm/request` and `llm/response`, with what the
    /// answer cost.
    ///
    /// # Errors
    ///
    /// Whatever [`Models::complete`](corduroy_core::Registry::complete) returned, or
    /// [`ModelError::Failed`] if the record could not be stored.
    pub fn complete(
        &self,
        request: ModelRequest,
        timeout: Duration,
    ) -> Result<ModelReply, ModelError> {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|message| {
                let role = match message.role {
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };
                json!({"role": role, "text": message.text_content()})
            })
            .collect();
        let asked = json!({"model": request.model, "system": request.system, "messages": messages});
        let failed = |error: LogError| ModelError::Failed(error.to_string());
        self.record(Source::Plugin(self.plugin.clone()), "llm/request", &asked)
            .map_err(failed)?;
        let model = request.model.clone();
        let answer = self.reach.models.complete(request, timeout);
        let mut answered = serde_json::Map::new();
        answered.insert("model".to_owned(), json!(model));
        answered.insert("ok".to_owned(), json!(answer.is_ok()));
        let output = match &answer {
            Ok(reply) => {
                let counts = reply.usage.counts();
                answered.extend(counts.map(|(key, count)| (key.to_owned(), json!(count))));
                if let Some(stop) = reply.stop {
                    answered.insert("stop".to_owned(), json!(stop.as_str()));
                }
                reply.message.text_content()
            }
            Err(error) => error.to_string(),
        };
        answered.insert("output".to_owned(), json!(output));
        self.record(
            Source::Plugin(self.plugin.clone()),
            "llm/response",
            &Value::Object(answered),
        )
        .map_err(failed)?;
        answer
    }

    /// Ask the gates about the call `id` to `tool`, recording their decision. `Some` with
    /// why the call may not run, if it may not.
    fn gate(
        &self,
        id: &str,
        tool: &str,
        input: &Value,
        read_only: bool,
    ) -> Result<Option<String>, ToolError> {
        let caller = Source::Plugin(self.plugin.clone()).to_string();
        let session = call::current().map(|now| now.session.as_str().to_owned());
        let request = json!({
            "session": session, "id": id, "tool": tool, "input": input,
            "read-only": read_only, "caller": caller,
        });
        let Some(decision) = self.reach.gates.decide(TOOL_CALL, &request.to_string()) else {
            return Ok(None);
        };
        let recorded = json!({
            "point": TOOL_CALL, "id": id, "tool": tool, "verdict": decision.verdict.kind(),
            "reason": decision.verdict.reason(), "gate": decision.gate, "caller": caller,
        });
        self.record(Source::Harness, "gate/decision", &recorded)
            .map_err(unrecorded)?;
        Ok(match decision.verdict {
            Verdict::Allow => None,
            Verdict::Deny(reason) => Some(format!("denied by gate `{}`: {reason}", decision.gate)),
            Verdict::Ask(reason) => Some(format!(
                "gate `{}` asked for a person's approval, which a plugin's call cannot wait \
                 for: {reason}",
                decision.gate
            )),
        })
    }

    /// Record `payload` under `topic`, in the session the thread serves.
    fn record(&self, source: Source, topic: &str, payload: &Value) -> Result<(), LogError> {
        let draft = Draft::new(source, topic).payload(payload.to_string());
        let draft = match call::current() {
            Some(now) => draft.session(now.session),
            None => draft,
        };
        self.reach.events.emit(draft).map(drop)
    }
}

/// A record that could not be stored, as the tool call's failure.
#[expect(
    clippy::needless_pass_by_value,
    reason = "handed to `map_err`, which passes the error by value"
)]
fn unrecorded(error: LogError) -> ToolError {
    ToolError::Failed(format!("the call could not be recorded: {error}"))
}

/// A `tool/result` payload: the result's text as `output`, and its blocks as `content` when
/// it is anything but one block of text. A call that failed, for `failure`, says why as
/// `error`; one whose tool said what its result came to says that as `returned` (a
/// prototype: G34; X42).
fn result_payload(id: &str, tool: &str, failure: Option<Failure>, output: &ToolOutput) -> Value {
    let ok = failure.is_none();
    let mut payload = json!({"id": id, "tool": tool, "ok": ok, "output": output.to_text()});
    let Some(fields) = payload.as_object_mut() else {
        return payload;
    };
    if let Some(failure) = failure {
        fields.insert("error".to_owned(), json!(failure.as_str()));
    }
    if let Some(returned) = output.returned() {
        fields.insert(
            "returned".to_owned(),
            crate::session::returned_json(*returned),
        );
    }
    if !matches!(output.content(), [Content::Text(_)]) {
        let blocks = output.content().iter().map(|block| match block {
            Content::Image { mime_type, data } => {
                json!({"type": "image", "mime_type": mime_type, "data": BASE64.encode(data)})
            }
            text => json!({"type": "text", "text": text.to_string()}),
        });
        fields.insert("content".to_owned(), blocks.collect());
    }
    payload
}
