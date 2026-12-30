//! The TLS accept loop, on a runtime and thread of its own so callers stay blocking.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use axum::{Extension, Router};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use inv_core::ApiResult;
use rustls::ServerConfig;
use tokio::net::TcpStream;
use tokio::sync::{oneshot, Semaphore};
use tokio_rustls::TlsAcceptor;

use crate::session::Shared;
use crate::{http, net};

const MAX_CONNECTIONS: usize = 64;
/// A browser opens up to six to one server.
const MAX_CONNECTIONS_PER_DEVICE: usize = 8;

pub struct Server {
    running: Mutex<Option<(oneshot::Sender<()>, JoinHandle<()>)>>,
}

impl Server {
    pub fn spawn(
        listener: TcpListener,
        tls: Arc<ServerConfig>,
        shared: Arc<Shared>,
        request_timeout: Duration,
    ) -> ApiResult<Self> {
        listener.set_nonblocking(true).map_err(|_| net::cannot_listen())?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| net::cannot_listen())?;
        let listener = {
            let _inside = runtime.enter();
            tokio::net::TcpListener::from_std(listener).map_err(|_| net::cannot_listen())?
        };
        let (stop, stopped) = oneshot::channel();
        let thread = thread::Builder::new()
            .name("phone-bridge".into())
            .spawn(move || {
                runtime.block_on(async {
                    let watched = shared.clone();
                    tokio::spawn(async move { watched.watch_expiry().await });
                    let router = http::router(shared, request_timeout);
                    tokio::select! {
                        () = accept(listener, TlsAcceptor::from(tls), router, request_timeout) => {}
                        _ = stopped => {}
                    }
                });
                // Dropping the runtime closes the listener and every open connection.
            })
            .map_err(|_| net::cannot_listen())?;
        Ok(Self { running: Mutex::new(Some((stop, thread))) })
    }

    pub fn shut_down(&self) {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner).take();
        let Some((stop, thread)) = running else { return };
        // Either end may already be gone, which is the state being asked for.
        let _ = stop.send(());
        // An event receiver may stop the bridge from the server thread itself.
        if thread.thread().id() != thread::current().id() {
            let _ = thread.join();
        }
    }
}

async fn accept(listener: tokio::net::TcpListener, tls: TlsAcceptor, router: Router, timeout: Duration) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let devices = Devices::default();
    loop {
        let Ok(slot) = slots.clone().acquire_owned().await else { return };
        match listener.accept().await {
            Ok((stream, peer)) => {
                // Refusing drops the stream, which hangs up.
                let Some(share) = Share::claim(&devices, peer.ip()) else { continue };
                let (tls, router) = (tls.clone(), router.clone());
                tokio::spawn(async move {
                    serve(stream, peer, tls, router, timeout).await;
                    drop((slot, share));
                });
            }
            // Out of file handles and the like: wait rather than spin.
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// Open connections per address.
type Devices = Arc<Mutex<HashMap<IpAddr, usize>>>;

/// One of a device's connections, given back on drop.
struct Share {
    devices: Devices,
    ip: IpAddr,
}

impl Share {
    fn claim(devices: &Devices, ip: IpAddr) -> Option<Self> {
        let mut open = devices.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(ip).or_insert(0);
        (*count < MAX_CONNECTIONS_PER_DEVICE).then(|| {
            *count += 1;
            Self { devices: devices.clone(), ip }
        })
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        let mut open = self.devices.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

async fn serve(stream: TcpStream, peer: SocketAddr, tls: TlsAcceptor, router: Router, timeout: Duration) {
    let Ok(Ok(stream)) = tokio::time::timeout(timeout, tls.accept(stream)).await else {
        return;
    };
    let service = TowerToHyperService::new(router.layer(Extension(peer)));
    // A phone dropping off the Wi-Fi mid-request is normal and needs no report.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        // Also runs while a kept-alive connection waits for its next request.
        .header_read_timeout(timeout)
        .serve_connection(TokioIo::new(stream), service)
        .await;
}
