use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use inv_core::{LookupResult, ProductInfo};

use crate::providers::{Concurrent, OpenFacts, OpenLibrary, UpcItemDb, REQUEST_TIMEOUT};
use crate::{canonical, normalize};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// The source could not be reached in time.
    #[error("could not reach the source")]
    Network,
    /// The source answered with something unusable.
    #[error("unusable answer: {0}")]
    Response(String),
}

pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn accepts(&self, code: &str) -> bool;
    fn find(&self, code: &str) -> Result<Option<ProductInfo>, ProviderError>;
}

pub(crate) type Answer = Result<Option<ProductInfo>, ProviderError>;

/// Runs a provider on its own thread, so a caller can stop waiting for it.
pub(crate) fn ask(provider: Arc<dyn Provider>, code: &str) -> Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    let code = code.to_owned();
    std::thread::spawn(move || {
        // The receiver is gone when the caller gave up.
        let _ = tx.send(provider.find(&code));
    });
    rx
}

/// Tries providers in order until one knows the product.
pub struct Lookup {
    providers: Vec<Arc<dyn Provider>>,
    per_provider: Duration,
    overall: Duration,
}

impl Lookup {
    pub fn new(providers: Vec<Box<dyn Provider>>) -> Self {
        Self {
            providers: providers.into_iter().map(Arc::from).collect(),
            // A little over the request timeout, so a source reports its own timeout first.
            per_provider: REQUEST_TIMEOUT + Duration::from_millis(500),
            overall: Duration::from_secs(8),
        }
    }

    /// The default public sources.
    pub fn online() -> Self {
        let facts = |name, host| Box::new(OpenFacts::new(name, host)) as Box<dyn Provider>;
        Self::new(vec![
            Box::new(OpenLibrary::new("https://openlibrary.org")),
            Box::new(Concurrent::new(
                "Open Facts",
                vec![
                    facts("Open Food Facts", "https://world.openfoodfacts.org"),
                    facts("Open Products Facts", "https://world.openproductsfacts.org"),
                    facts("Open Beauty Facts", "https://world.openbeautyfacts.org"),
                ],
            )),
            Box::new(UpcItemDb::new("https://api.upcitemdb.com")),
        ])
    }

    pub fn with_budget(mut self, per_provider: Duration, overall: Duration) -> Self {
        self.per_provider = per_provider;
        self.overall = overall;
        self
    }

    pub fn find(&self, code: &str) -> LookupResult {
        let Some(code) = canonical(code).and_then(|c| normalize(&c)) else {
            return LookupResult::Invalid;
        };
        let deadline = Instant::now() + self.overall;
        let (mut tried, mut unreachable) = (0, 0);
        for provider in self.providers.iter().filter(|p| p.accepts(&code)) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            tried += 1;
            let answer = ask(provider.clone(), &code).recv_timeout(left.min(self.per_provider));
            match answer {
                Ok(Ok(Some(product))) => return LookupResult::Found { product },
                Ok(Err(ProviderError::Network)) | Err(RecvTimeoutError::Timeout) => unreachable += 1,
                Ok(Ok(None) | Err(ProviderError::Response(_))) | Err(RecvTimeoutError::Disconnected) => {}
            }
        }
        if tried > 0 && unreachable == tried {
            LookupResult::Offline
        } else {
            LookupResult::NotFound
        }
    }
}
