use inv_core::ProductInfo;
use serde_json::Value;

use super::http::{str_at, Http};
use crate::{text, Provider, ProviderError};

/// Best first: the shop's languages, then whatever the product was entered in.
const NAME_FIELDS: [&str; 12] = [
    "product_name_da",
    "product_name_sv",
    "product_name_nb",
    "product_name_no",
    "product_name_en",
    "product_name",
    "generic_name_da",
    "generic_name_sv",
    "generic_name_nb",
    "generic_name_no",
    "generic_name_en",
    "generic_name",
];
const OTHER_FIELDS: &str = "brands,categories,categories_tags,quantity";

/// The v2 API shared by Open Food, Products and Beauty Facts.
pub struct OpenFacts {
    name: String,
    http: Http,
}

impl OpenFacts {
    pub fn new(name: &str, base_url: &str) -> Self {
        Self { name: name.to_owned(), http: Http::new(base_url) }
    }

    fn product(&self, product: &Value) -> Option<ProductInfo> {
        let name = NAME_FIELDS.iter().map(|f| text::name(str_at(product, f))).find(|n| !n.is_empty())?;
        let mut category = text::category(str_at(product, "categories").split(','));
        if category.is_empty() {
            let tags = product.get("categories_tags").and_then(Value::as_array);
            category = text::category(tags.into_iter().flatten().filter_map(Value::as_str));
        }
        Some(ProductInfo {
            name,
            brand: text::brand(str_at(product, "brands")),
            category,
            unit: text::unit(str_at(product, "quantity")),
            source: self.name.clone(),
        })
    }
}

impl Provider for OpenFacts {
    fn name(&self) -> &str {
        &self.name
    }

    fn accepts(&self, _code: &str) -> bool {
        true
    }

    fn find(&self, code: &str) -> Result<Option<ProductInfo>, ProviderError> {
        let path = format!("/api/v2/product/{code}.json?fields={},{OTHER_FIELDS}", NAME_FIELDS.join(","));
        let body = self.http.get_json(&path)?;
        Ok(body.as_ref().and_then(|b| b.get("product")).and_then(|p| self.product(p)))
    }
}
