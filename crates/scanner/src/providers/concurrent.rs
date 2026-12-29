use std::sync::Arc;

use inv_core::ProductInfo;

use crate::lookup::ask;
use crate::{Provider, ProviderError};

/// Asks several sources at once. Earlier ones win when more than one knows the product.
pub struct Concurrent {
    name: String,
    sources: Vec<Arc<dyn Provider>>,
}

impl Concurrent {
    pub fn new(name: &str, sources: Vec<Box<dyn Provider>>) -> Self {
        Self { name: name.to_owned(), sources: sources.into_iter().map(Arc::from).collect() }
    }
}

impl Provider for Concurrent {
    fn name(&self) -> &str {
        &self.name
    }

    fn accepts(&self, code: &str) -> bool {
        self.sources.iter().any(|s| s.accepts(code))
    }

    fn find(&self, code: &str) -> Result<Option<ProductInfo>, ProviderError> {
        let pending: Vec<_> =
            self.sources.iter().filter(|s| s.accepts(code)).map(|s| ask(s.clone(), code)).collect();
        let mut reached = false;
        let mut bad_answer = None;
        for answer in pending {
            match answer.recv() {
                Ok(Ok(Some(product))) => return Ok(Some(product)),
                Ok(Ok(None)) => reached = true,
                Ok(Err(ProviderError::Network)) | Err(_) => {}
                Ok(Err(error)) => bad_answer = Some(error),
            }
        }
        match bad_answer {
            _ if reached => Ok(None),
            Some(error) => Err(error),
            None => Err(ProviderError::Network),
        }
    }
}
