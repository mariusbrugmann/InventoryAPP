//! A proxy in front of a real server that can lose or stall chosen requests.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)] // Each test program uses its own selection.
pub enum Fate {
    Pass,
    /// The server never sees it.
    Drop,
    /// The server handles it, but the reply is lost.
    LoseReply,
    /// Accepted, never answered.
    Hang,
}

/// `decide` gets the request line, for example `GET /v1/events?after=0&limit=500 HTTP/1.1`.
/// Returns the proxy's address.
pub fn gate(target: String, decide: impl Fn(&str) -> Fate + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let decide = Arc::new(decide);
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let (target, decide) = (target.clone(), decide.clone());
            std::thread::spawn(move || serve(client.unwrap(), &target, &*decide));
        }
    });
    url
}

/// One request per connection, so every request is judged by itself.
fn serve(mut client: TcpStream, target: &str, decide: &dyn Fn(&str) -> Fate) {
    let Some(request) = read_request(&mut client) else { return };
    let line_end = request.iter().position(|b| *b == b'\r').unwrap();
    let line = String::from_utf8_lossy(&request[..line_end]).into_owned();
    let fate = decide(&line);
    match fate {
        Fate::Drop => return,
        Fate::Hang => return std::thread::sleep(Duration::from_secs(600)),
        Fate::Pass | Fate::LoseReply => {}
    }
    let Ok(mut upstream) = TcpStream::connect(target.trim_start_matches("http://")) else { return };
    upstream.write_all(&request[..line_end]).unwrap();
    upstream.write_all(b"\r\nconnection: close").unwrap();
    upstream.write_all(&request[line_end..]).unwrap();
    let mut reply = Vec::new();
    let _ = upstream.read_to_end(&mut reply);
    if fate == Fate::Pass {
        let _ = client.write_all(&reply);
    }
    let _ = client.shutdown(Shutdown::Both);
}

fn read_request(client: &mut TcpStream) -> Option<Vec<u8>> {
    let mut request = Vec::new();
    let mut buffer = [0; 65536];
    loop {
        if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
            let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
            if request.len() >= end + 4 + length {
                return Some(request);
            }
        }
        match client.read(&mut buffer) {
            Ok(n @ 1..) => request.extend_from_slice(&buffer[..n]),
            _ => return None,
        }
    }
}
