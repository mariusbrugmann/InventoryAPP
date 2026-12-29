//! A few-line HTTP server so providers are exercised over a real socket.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub struct Reply {
    status: u16,
    body: &'static str,
    delay: Duration,
}

impl Reply {
    pub fn ok(body: &'static str) -> Self {
        Self::status(200, body)
    }
    pub fn status(status: u16, body: &'static str) -> Self {
        Self { status, body, delay: Duration::ZERO }
    }
    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

#[derive(Clone, Default)]
pub struct Request {
    pub path: String,
    pub user_agent: String,
}

pub struct Mock {
    pub url: String,
    seen: Arc<Mutex<Vec<Request>>>,
}

impl Mock {
    pub fn start(handler: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let handler = Arc::new(handler);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (handler, log) = (handler.clone(), log.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut request = Request::default();
                    let mut line = String::new();
                    while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                        if let Some(rest) = line.strip_prefix("GET ") {
                            request.path = rest.split(' ').next().unwrap_or_default().to_owned();
                        } else if line.to_ascii_lowercase().starts_with("user-agent:") {
                            request.user_agent = line[11..].trim().to_owned();
                        }
                        line.clear();
                    }
                    log.lock().unwrap().push(request.clone());
                    let reply = handler(&request);
                    std::thread::sleep(reply.delay);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        reply.status,
                        reply.body.len(),
                        reply.body
                    );
                });
            }
        });
        Self { url, seen }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }
}

/// A port that was just free, so connecting to it is refused.
pub fn unreachable_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}
