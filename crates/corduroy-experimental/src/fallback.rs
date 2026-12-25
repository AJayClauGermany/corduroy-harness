//! `x-fallback`: a provider made of two, the second asked when the first cannot answer.
//!
//! **A prototype** of one answer to G21 in `docs/open-questions.md` (who falls back to
//! another model). Today nobody does: a model that still fails after its provider's
//! retries ends the run. Here falling back is a provider's, built over two others: it asks
//! the first as the loop would, and when that fails it tells the harness (a `model/retry`
//! that names it under `by`) and asks the second for a model of its own. It does not where
//! that would hide what the person has to mend (the first one's key), or could not help (a
//! request too large for the first model, or for the second). The reply says which model answered
//! ([`ModelReply::answered_by`](corduroy_harness::ModelReply::answered_by)), so the
//! record does not name the model that was asked. Nothing is promised of it;
//! `docs/prototypes.md` says what it found.
//!
//! Both are looked up by name in [`Models`] for every request, as the loop
//! looks its own up, so unloading or swapping either takes effect at the next request.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use corduroy_harness::core::{
    BYTES_PER_TOKEN, MODELS, Message, ModelInfo, Models, Part, Plugin, ToolSpec, plugin_fn,
};
use corduroy_harness::{
    Asking, ModelReply, ModelRequest, Provider, ProviderError, ProviderErrorKind, Reports, Retry,
    as_model, asked,
};

/// The two providers a fallback is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Both {
    /// The provider asked first, by its name in [`Models`].
    pub first: String,
    /// The provider asked when the first cannot answer, by its name in [`Models`].
    pub second: String,
    /// The model the second is asked for.
    pub model: String,
}

impl Both {
    /// `first`, and `second` asked for `model` when it cannot answer.
    #[must_use]
    pub fn new(
        first: impl Into<String>,
        second: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            first: first.into(),
            second: second.into(),
            model: model.into(),
        }
    }
}

/// The extension, as the plugin `name`: a provider registered under that name.
///
/// The loop asks it when it is told to
/// ([`Harness::with_provider`](corduroy_harness::Harness::with_provider)), and it leaves
/// with the plugin.
#[must_use]
pub fn fallback(name: impl Into<String>, both: Both) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[MODELS], move |ctx| {
        let models = ctx.injected::<Models>(MODELS)?;
        let provider = Fallback {
            name: name.clone(),
            both: both.clone(),
            models: Arc::clone(&models),
        };
        models.register(ctx, name.clone(), as_model(Arc::new(provider)))?;
        Ok(())
    })
}

struct Fallback {
    name: String,
    both: Both,
    models: Arc<Models>,
}

impl Fallback {
    fn provider(&self, name: &str) -> Result<Arc<dyn Provider>, ProviderError> {
        asked(&self.models, name).ok_or_else(|| {
            ProviderError::new(format!("no model provider is registered as `{name}`"))
                .of(ProviderErrorKind::Unreachable)
        })
    }

    async fn first(
        &self,
        request: &ModelRequest,
        reports: &dyn Reports,
    ) -> Result<ModelReply, ProviderError> {
        self.provider(&self.both.first)?
            .complete_reporting(request, reports)
            .await
    }
}

impl Fallback {
    /// Why the second model is not asked, where it says what it holds and `request` is more:
    /// the session's limits are the first model's, which may hold several times as much.
    fn too_large(&self, request: &ModelRequest) -> Option<String> {
        let Both { second, model, .. } = &self.both;
        let holds = self.models.get(second)?.describe(model).context_tokens?;
        let asked = tokens(request);
        (asked > holds).then(|| {
            format!(
                "`{second}/{model}` was not asked in its place: the request is about {asked} \
                 tokens and that model holds {holds}"
            )
        })
    }
}

/// About how many tokens of a model's context `request` takes, counted as the core counts
/// them.
fn tokens(request: &ModelRequest) -> u64 {
    let said = |message: &Message| -> usize {
        let part = |part: &Part| match part {
            Part::Text(text) => text.len(),
            Part::ToolCall(call) => call.name.len() + call.input.len(),
            Part::ToolResult(result) => result.output.to_text().len(),
            _ => 0,
        };
        message.parts.iter().map(part).sum()
    };
    let offered =
        |tool: &ToolSpec| tool.name.len() + tool.description.len() + tool.input_schema.len();
    let bytes = request.system.len()
        + request.messages.iter().map(said).sum::<usize>()
        + request.tools.iter().map(offered).sum::<usize>();
    u64::try_from(bytes)
        .unwrap_or(u64::MAX)
        .div_ceil(u64::from(BYTES_PER_TOKEN))
}

#[async_trait]
impl Provider for Fallback {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.complete_reporting(request, &()).await
    }

    async fn complete_reporting(
        &self,
        request: &ModelRequest,
        reports: &dyn Reports,
    ) -> Result<ModelReply, ProviderError> {
        let error = match self.first(request, reports).await {
            Ok(reply) => return Ok(reply),
            // Another model would be sent the same request: making it smaller is
            // compaction's work. And a key that is refused is the person's to put right: an
            // answer from elsewhere would hide it.
            Err(error)
                if matches!(
                    error.kind(),
                    ProviderErrorKind::ContextOverflow | ProviderErrorKind::Auth
                ) =>
            {
                return Err(error);
            }
            Err(error) => error,
        };
        if let Some(why) = self.too_large(request) {
            return Err(ProviderError::new(format!("{error}; {why}")).of(error.kind()));
        }
        let second = self.provider(&self.both.second)?;
        reports.retry(&Retry::new(1, error, Duration::ZERO).by(self.name.clone()));
        let mut request = request.clone();
        request.model.clone_from(&self.both.model);
        let reply = second.complete_reporting(&request, reports).await?;
        Ok(reply.answered_by(format!("{}/{}", self.both.second, self.both.model)))
    }

    fn describe(&self, model: &str) -> ModelInfo {
        self.models
            .get(&self.both.first)
            .map_or_else(ModelInfo::unknown, |first| first.describe(model))
    }

    fn asking(&self, model: &str) -> Asking {
        asked(&self.models, &self.both.first).map_or_else(Asking::new, |first| first.asking(model))
    }
}
