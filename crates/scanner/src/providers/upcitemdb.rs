use inv_core::ProductInfo;

use super::http::{str_at, Http};
use crate::{text, Provider, ProviderError};

/// The free trial endpoint: a small daily quota, so it is asked last.
pub struct UpcItemDb {
    http: Http,
}

impl UpcItemDb {
    pub fn new(base_url: &str) -> Self {
        Self { http: Http::new(base_url) }
    }
}

impl Provider for UpcItemDb {
    fn name(&self) -> &str {
        "UPCitemdb"
    }

    fn accepts(&self, _code: &str) -> bool {
        true
    }

    fn find(&self, code: &str) -> Result<Option<ProductInfo>, ProviderError> {
        let body = self.http.get_json(&format!("/prod/trial/lookup?upc={code}"))?;
        let Some(item) = body.as_ref().and_then(|b| b.get("items")).and_then(|i| i.get(0)) else {
            return Ok(None);
        };
        let title = text::name(str_at(item, "title"));
        Ok((!title.is_empty()).then(|| ProductInfo {
            name: title,
            brand: text::brand(str_at(item, "brand")),
            category: text::category(str_at(item, "category").split('>')),
            unit: text::unit(str_at(item, "size")),
            source: self.name().to_owned(),
        }))
    }
}
