use inv_core::ProductInfo;

use super::http::{str_at, Http};
use crate::{text, Provider, ProviderError};

pub struct OpenLibrary {
    http: Http,
}

impl OpenLibrary {
    pub fn new(base_url: &str) -> Self {
        Self { http: Http::new(base_url) }
    }
}

impl Provider for OpenLibrary {
    fn name(&self) -> &str {
        "Open Library"
    }

    fn accepts(&self, code: &str) -> bool {
        code.len() == 13 && (code.starts_with("978") || code.starts_with("979"))
    }

    fn find(&self, code: &str) -> Result<Option<ProductInfo>, ProviderError> {
        let path = format!("/api/books?bibkeys=ISBN:{code}&format=json&jscmd=data");
        let body = self.http.get_json(&path)?;
        let Some(book) = body.as_ref().and_then(|b| b.get(format!("ISBN:{code}"))) else {
            return Ok(None);
        };
        let title = text::name(str_at(book, "title"));
        let publisher = book.get("publishers").and_then(|p| p.get(0)).map_or("", |p| str_at(p, "name"));
        Ok((!title.is_empty()).then(|| ProductInfo {
            name: title,
            brand: text::name(publisher),
            category: "Books".to_owned(),
            unit: String::new(),
            source: self.name().to_owned(),
        }))
    }
}
