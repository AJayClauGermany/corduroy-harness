//! `x-fallback`: a provider made of two, the second asked when the first cannot answer.
//!
//! **A prototype** of one answer to G21 in `docs/open-questions.md` (who falls back to
//! another model). Today nobody does: a model that still fails after its provider's
//! retries ends the run. Here falling back is a provider's, built over two others: it asks
//! the first as the loop would, and when that fails for anything but a request too large
//! for the model, it tells the harness (a `model/retry` that names it under `by`) and asks
//! the second for a model of its own. The reply says which model answered
//! ([`ModelReply::answered_by`](corduroy_harness::ModelReply::answered_by)), so the
//! record does not name the model that was asked. Nothing is promised of it;
//! `docs/prototypes.md` says what it found.
//!
//! Both providers are looked up by name in [`Providers`] for every request, as the loop
//! looks its own up, so unloading or swapping either takes effect at the next request.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use corduroy_harness::core::{ModelInfo, Plugin, plugin_fn};
use corduroy_harness::{
    Asking, ModelReply, ModelRequest, PROVIDERS, Provider, ProviderError, ProviderErrorKind,
    Providers, Reports, Retry,
};

/// The two providers a fallback is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Both {
    /// The provider asked first, by its name in [`Providers`].
    pub first: String,
    /// The provider asked when the first cannot answer, by its name in [`Providers`].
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
    plugin_fn(name.clone(), &[PROVIDERS], move |ctx| {
        let providers = ctx.injected::<Providers>(PROVIDERS)?;
        let provider = Fallback {
            name: name.clone(),
            both: both.clone(),
            providers: Arc::clone(&providers),
        };
        providers.register(ctx, name.clone(), Arc::new(provider))?;
        Ok(())
    })
}

struct Fallback {
    name: String,
    both: Both,
    providers: Arc<Providers>,
}

impl Fallback {
    fn provider(&self, name: &str) -> Result<Arc<dyn Provider>, ProviderError> {
        self.providers.get(name).ok_or_else(|| {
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
            // compaction's work.
            Err(error) if error.kind() == ProviderErrorKind::ContextOverflow => return Err(error),
            Err(error) => error,
        };
        let second = self.provider(&self.both.second)?;
        reports.retry(&Retry::new(1, error, Duration::ZERO).by(self.name.clone()));
        let mut request = request.clone();
        request.model.clone_from(&self.both.model);
        let reply = second.complete_reporting(&request, reports).await?;
        Ok(reply.answered_by(format!("{}/{}", self.both.second, self.both.model)))
    }

    fn describe(&self, model: &str) -> ModelInfo {
        self.providers
            .get(&self.both.first)
            .map_or_else(ModelInfo::unknown, |first| first.describe(model))
    }

    fn asking(&self, model: &str) -> Asking {
        self.providers
            .get(&self.both.first)
            .map_or_else(Asking::new, |first| first.asking(model))
    }
}
