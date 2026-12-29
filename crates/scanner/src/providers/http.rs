use std::time::Duration;

use serde_json::Value;

use crate::ProviderError;

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(4);
const USER_AGENT: &str = "InventoryApp/0.1";

pub(super) struct Http {
    agent: ureq::Agent,
    base: String,
}

impl Http {
    pub fn new(base: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .user_agent(USER_AGENT)
            .http_status_as_error(false)
            .build();
        Self { agent: config.into(), base: base.trim_end_matches('/').to_owned() }
    }

    /// `None` when the source says it has no such thing.
    pub fn get_json(&self, path: &str) -> Result<Option<Value>, ProviderError> {
        let url = format!("{}{path}", self.base);
        let mut response = self.agent.get(&url).call().map_err(|_| ProviderError::Network)?;
        let status = response.status();
        if status.as_u16() == 404 {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(ProviderError::Response(format!("HTTP {}", status.as_u16())));
        }
        let body = response.body_mut().read_to_string().map_err(|_| ProviderError::Network)?;
        serde_json::from_str(&body).map(Some).map_err(|e| ProviderError::Response(e.to_string()))
    }
}

/// A string field, or "" when it is missing or not a string.
pub(super) fn str_at<'a>(object: &'a Value, key: &str) -> &'a str {
    object.get(key).and_then(Value::as_str).unwrap_or_default()
}
