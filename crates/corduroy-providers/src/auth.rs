//! A provider's credential, taken from the [`Secrets`] registry for every request.

use std::sync::Arc;

use anyhow::anyhow;
use async_trait::async_trait;
use corduroy_harness::core::Secrets;
use oi_kit_providers::api_client::{AuthMethod, AuthProvider};

/// How a credential is written into a request.
enum Scheme {
    /// `Authorization: Bearer <value>`.
    Bearer,
    /// `x-api-key: <value>`.
    ApiKey,
}

/// The secret named `name`, revealed each time a request is sent.
struct FromSecret {
    secrets: Arc<Secrets>,
    name: String,
    scheme: Scheme,
    /// The address the provider's requests go to.
    url: String,
}

#[async_trait]
impl AuthProvider for FromSecret {
    async fn get_auth_header(&self) -> anyhow::Result<(String, String)> {
        // Revealing may take a while (a token renewed over the network), so it is not done
        // on a thread the executor needs. The reason never holds the value:
        // `Secret::reveal` promises as much.
        let (secrets, name, url) = (
            Arc::clone(&self.secrets),
            self.name.clone(),
            self.url.clone(),
        );
        // A secret is not written into a request that would go in the clear, or to a host name
        // it does not list: an agent file cannot point a key somewhere its owner did not say.
        // The value is had first, so that a secret that cannot be read says why itself.
        let reveal = move || {
            let value = secrets.reveal(&name)?;
            secrets.may_go(&name, &url)?;
            Ok::<_, String>(value)
        };
        let value = tokio::task::spawn_blocking(reveal)
            .await
            .map_err(|_| anyhow!("secret `{}` could not be revealed", self.name))?
            .map_err(|why| anyhow!("secret `{}`: {why}", self.name))?;
        Ok(match self.scheme {
            Scheme::Bearer => ("Authorization".to_owned(), format!("Bearer {value}")),
            Scheme::ApiKey => ("x-api-key".to_owned(), value),
        })
    }
}

/// The secret `name` of `secrets`, sent to `url` as a bearer token.
pub(crate) fn bearer(secrets: Arc<Secrets>, name: String, url: String) -> AuthMethod {
    AuthMethod::Custom(Box::new(FromSecret {
        secrets,
        name,
        scheme: Scheme::Bearer,
        url,
    }))
}

/// The secret `name` of `secrets`, sent to `url` as Anthropic's `x-api-key`.
pub(crate) fn api_key(secrets: Arc<Secrets>, name: String, url: String) -> AuthMethod {
    AuthMethod::Custom(Box::new(FromSecret {
        secrets,
        name,
        scheme: Scheme::ApiKey,
        url,
    }))
}
