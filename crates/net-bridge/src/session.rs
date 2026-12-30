//! One pairing: its secrets, its lifetime and the phones that joined.

use std::collections::{HashSet, VecDeque};
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use inv_core::{now_ms, ApiResult, PhoneSession, Scan, ScanSource};

use crate::{qr, secret, Asset, BridgeEvent, EventSink};

const MAX_WRONG_CODES: u32 = 5;
/// Far more than a phone could have waiting to be resent.
const REMEMBERED_SCANS: usize = 10_000;
const MAX_PHONES: usize = 8;
const MAX_NAME_CHARS: usize = 40;
const UNNAMED: &str = "Phone";

pub struct Session {
    token: String,
    code: String,
    url: String,
    qr_svg: String,
    lifetime: Duration,
    deadline: Instant,
    expires_at: i64,
    wrong_codes: u32,
    ended: bool,
    phones: Vec<(IpAddr, String)>,
    seen: SeenIds,
}

pub enum Pairing {
    Accepted(String),
    Wrong,
    /// This attempt was one too many; the session is over.
    Locked,
}

impl Session {
    pub fn new(ip: IpAddr, port: u16, lifetime: Duration) -> ApiResult<Self> {
        let token = secret::token()?;
        let url = format!("https://{ip}:{port}/p/{token}/");
        let mut session = Self {
            qr_svg: qr::svg(&url)?,
            code: secret::six_digits()?,
            token,
            url,
            lifetime,
            deadline: Instant::now(),
            expires_at: 0,
            wrong_codes: 0,
            ended: false,
            phones: Vec::new(),
            seen: SeenIds::default(),
        };
        session.extend();
        Ok(session)
    }

    fn extend(&mut self) {
        self.deadline = Instant::now() + self.lifetime;
        self.expires_at = now_ms() + self.lifetime.as_millis() as i64;
    }

    /// True if it had not already been closed.
    fn close(&mut self) -> bool {
        // Callers judge whether a session is still worth showing by its expiry.
        self.expires_at = self.expires_at.min(now_ms());
        !std::mem::replace(&mut self.ended, true)
    }

    pub fn is_live(&self) -> bool {
        !self.ended && Instant::now() < self.deadline
    }

    pub fn admits(&self, token: &str) -> bool {
        secret::matches(token, &self.token) && self.is_live()
    }

    pub fn pair(&mut self, code: &str) -> Pairing {
        let typed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if secret::matches(&typed, &self.code) {
            return Pairing::Accepted(self.token.clone());
        }
        self.wrong_codes += 1;
        if self.wrong_codes < MAX_WRONG_CODES {
            Pairing::Wrong
        } else {
            Pairing::Locked
        }
    }

    pub fn join(&mut self, phone: IpAddr, name: &str) {
        let name = clean_name(name);
        match self.phones.iter().position(|(ip, _)| *ip == phone) {
            Some(known) => self.phones[known].1 = name,
            None if self.phones.len() < MAX_PHONES => self.phones.push((phone, name)),
            None => {}
        }
    }

    /// `None` when this scan has arrived before: the phone resends one whose answer it lost.
    pub fn scan(&mut self, phone: IpAddr, id: &str, code: &str) -> Option<Scan> {
        self.extend();
        if !self.seen.insert(id) {
            return None;
        }
        let device = self.phones.iter().find(|(ip, _)| *ip == phone).map_or(UNNAMED, |(_, name)| name);
        Some(Scan {
            code: code.to_owned(),
            source: ScanSource::Phone,
            device: device.to_owned(),
            at: now_ms(),
        })
    }

    pub fn snapshot(&self) -> PhoneSession {
        PhoneSession {
            url: self.url.clone(),
            qr_svg: self.qr_svg.clone(),
            code: self.code.clone(),
            expires_at: self.expires_at,
            phones: self.phones.iter().map(|(_, name)| name.clone()).collect(),
        }
    }
}

/// The latest scan ids, oldest forgotten first.
#[derive(Default)]
struct SeenIds {
    known: HashSet<String>,
    order: VecDeque<String>,
}

impl SeenIds {
    /// False if the id was already there.
    fn insert(&mut self, id: &str) -> bool {
        if !self.known.insert(id.to_owned()) {
            return false;
        }
        self.order.push_back(id.to_owned());
        if self.order.len() > REMEMBERED_SCANS {
            if let Some(oldest) = self.order.pop_front() {
                self.known.remove(&oldest);
            }
        }
        true
    }
}

/// The name is shown in the app, so drop controls and the invisible characters that reorder text.
fn clean_name(name: &str) -> String {
    let visible: String = name
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
        .collect();
    let words: Vec<&str> = visible.split(' ').filter(|w| !w.is_empty()).collect();
    let name: String = words.join(" ").chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        UNNAMED.to_owned()
    } else {
        name
    }
}

/// What the request handlers and the owning `PhoneBridge` both reach.
pub struct Shared {
    session: Mutex<Session>,
    pub assets: Vec<Asset>,
    on_event: EventSink,
}

impl Shared {
    pub fn new(session: Session, assets: Vec<Asset>, on_event: EventSink) -> Self {
        Self { session: Mutex::new(session), assets, on_event }
    }

    pub fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Call without holding the lock: the receiver may ask for the session.
    pub fn emit(&self, event: BridgeEvent) {
        (self.on_event)(event);
    }

    pub fn end(&self) {
        if self.lock().close() {
            self.emit(BridgeEvent::Session(None));
        }
    }

    /// Announces the end of a session nobody scanned into.
    pub async fn watch_expiry(&self) {
        loop {
            let (deadline, ended) = {
                let session = self.lock();
                (session.deadline, session.ended)
            };
            if ended {
                return;
            }
            if Instant::now() >= deadline {
                return self.end();
            }
            tokio::time::sleep_until(deadline.into()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_scan_ids_are_remembered() {
        let mut seen = SeenIds::default();
        for n in 0..=REMEMBERED_SCANS {
            assert!(seen.insert(&n.to_string()));
        }
        assert!(!seen.insert("1"), "still within the limit");
        assert!(seen.insert("0"), "the oldest was forgotten");
        assert_eq!((seen.known.len(), seen.order.len()), (REMEMBERED_SCANS, REMEMBERED_SCANS));
    }
}
