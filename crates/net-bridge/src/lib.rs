//! HTTPS bridge a phone on the same network scans barcodes into.
//! See docs/ARCHITECTURE.md

mod cert;
mod http;
mod net;
mod pages;
mod qr;
mod secret;
mod server;
mod session;

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use inv_core::{ApiResult, PhoneSession, Scan};

use crate::server::Server;
use crate::session::{Session, Shared};

/// One file of the page a phone opens.
#[derive(Debug, Clone)]
pub struct Asset {
    /// Relative to the page, for example "index.html" or "scan.js".
    pub path: String,
    pub mime: String,
    pub body: Cow<'static, [u8]>,
}

#[derive(Debug, Clone)]
pub enum BridgeEvent {
    Scan(Scan),
    /// `None` = expired or stopped.
    Session(Option<PhoneSession>),
}

pub type EventSink = Arc<dyn Fn(BridgeEvent) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct BridgeOptions {
    /// A fixed port keeps the address stable between pairings; 0 takes any free one.
    pub preferred_port: u16,
    /// How long a pairing lasts without a scan.
    pub lifetime: Duration,
    /// How long a connection may take to send a request, or sit idle between two.
    pub request_timeout: Duration,
}

impl Default for BridgeOptions {
    fn default() -> Self {
        Self {
            preferred_port: 47800,
            lifetime: Duration::from_secs(10 * 60),
            request_timeout: Duration::from_secs(10),
        }
    }
}

/// A running pairing session. Dropping it stops the server.
pub struct PhoneBridge {
    shared: Arc<Shared>,
    server: Server,
    cert_pem: String,
}

impl PhoneBridge {
    pub fn start(data_dir: &Path, assets: Vec<Asset>, on_event: EventSink) -> ApiResult<Self> {
        Self::start_with(data_dir, assets, on_event, BridgeOptions::default())
    }

    pub fn start_with(
        data_dir: &Path,
        assets: Vec<Asset>,
        on_event: EventSink,
        options: BridgeOptions,
    ) -> ApiResult<Self> {
        let ip = net::lan_ip()?;
        let identity = cert::load_or_create(data_dir, ip)?;
        let listener = net::bind(options.preferred_port)?;
        let port = net::port_of(&listener)?;
        let session = Session::new(ip, port, options.lifetime)?;
        let shared = Arc::new(Shared::new(session, assets, on_event));
        let server = Server::spawn(listener, identity.tls, shared.clone(), options.request_timeout)?;
        Ok(Self { shared, server, cert_pem: identity.cert_pem })
    }

    pub fn session(&self) -> PhoneSession {
        self.shared.lock().snapshot()
    }

    /// The certificate phones are asked to trust.
    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    /// Ends the session and frees the port. Safe to call more than once.
    pub fn stop(&self) {
        self.server.shut_down();
        self.shared.end();
    }
}

impl Drop for PhoneBridge {
    fn drop(&mut self) {
        self.stop();
    }
}
