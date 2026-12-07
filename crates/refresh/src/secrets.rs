//! Provider credentials from AWS Secrets Manager (Req 13.9).
//!
//! Providers ask for a secret by name through [`SecretFn`]. Names resolve
//! under [`SECRET_PREFIX`]: a bare name such as `partner/api-key` becomes
//! `train-atlas/providers/partner/api-key`, and a name that already carries
//! the prefix is used as is. Anything that could escape the prefix (ARNs,
//! leading `/`, `.`/`..` segments, empty segments, characters Secrets Manager
//! does not allow) is rejected before any AWS call. The IAM policy is scoped
//! to the same prefix, so this is defense in depth.
//!
//! Use [`secrets_manager_secret_fn`] together with
//! [`SecretRegistry::wrap`](crate::providers::SecretRegistry::wrap) so every
//! fetched value is recorded for redaction.

use std::sync::Arc;

use crate::providers::{SecretFn, SecretRegistry};

/// Every provider secret lives under this prefix.
pub const SECRET_PREFIX: &str = "train-atlas/providers/";

/// Resolves a provider secret name to its full Secrets Manager id, rejecting
/// names that are outside [`SECRET_PREFIX`] or malformed.
pub fn resolve_secret_id(name: &str) -> anyhow::Result<String> {
    let rel = name.strip_prefix(SECRET_PREFIX).unwrap_or(name);
    if rel.is_empty() {
        anyhow::bail!("secret name {name:?} is empty");
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || "/_+=.@-".contains(c);
    if !rel.chars().all(allowed) {
        anyhow::bail!("secret name {name:?} contains characters outside [A-Za-z0-9/_+=.@-]");
    }
    if rel.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..") {
        anyhow::bail!("secret name {name:?} must stay under {SECRET_PREFIX}");
    }
    let id = format!("{SECRET_PREFIX}{rel}");
    if id.len() > 512 {
        anyhow::bail!("secret name {name:?} is too long");
    }
    Ok(id)
}

/// A [`SecretFn`] reading `SecretString` values from Secrets Manager under
/// [`SECRET_PREFIX`]. Errors never include the secret value.
pub fn secrets_manager_secret_fn(client: aws_sdk_secretsmanager::Client) -> SecretFn {
    Arc::new(move |name: String| {
        let client = client.clone();
        Box::pin(async move {
            let id = resolve_secret_id(&name)?;
            let out = client
                .get_secret_value()
                .secret_id(&id)
                .send()
                .await
                .map_err(|err| {
                    anyhow::anyhow!(
                        "GetSecretValue {id} failed: {}",
                        aws_sdk_secretsmanager::error::DisplayErrorContext(&err)
                    )
                })?;
            match out.secret_string() {
                Some(v) => Ok(v.to_owned()),
                None => anyhow::bail!("secret {id} has no SecretString"),
            }
        })
    })
}

/// Secrets Manager source wrapped by `registry`, ready for `ProviderContext`.
pub fn recorded_secret_fn(config: &aws_config::SdkConfig, registry: &SecretRegistry) -> SecretFn {
    registry.wrap(secrets_manager_secret_fn(aws_sdk_secretsmanager::Client::new(config)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_and_prefixed_names_resolve_under_prefix() {
        assert_eq!(resolve_secret_id("partner").unwrap(), "train-atlas/providers/partner");
        assert_eq!(
            resolve_secret_id("partner/api-key").unwrap(),
            "train-atlas/providers/partner/api-key"
        );
        assert_eq!(
            resolve_secret_id("train-atlas/providers/partner").unwrap(),
            "train-atlas/providers/partner"
        );
    }

    #[test]
    fn names_outside_prefix_are_rejected() {
        for bad in [
            "",
            "train-atlas/providers/",
            "/etc",
            "../other",
            "partner/../../x",
            "partner//x",
            "./x",
            "arn:aws:secretsmanager:us-east-1:123:secret:other",
            "has space",
        ] {
            assert!(resolve_secret_id(bad).is_err(), "{bad:?} should be rejected");
        }
    }
}
