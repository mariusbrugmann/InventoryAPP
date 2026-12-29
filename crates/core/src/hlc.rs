//! Hybrid logical clock: wall time that never runs backwards and orders events from
//! several registers the same way everywhere. The text form sorts like the value.

use std::fmt;

const MAX_MS: i64 = 9_999_999_999_999;
const MAX_COUNTER: u32 = 99_999;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hlc {
    pub ms: i64,
    pub counter: u32,
    pub device_id: String,
}

impl Hlc {
    /// Only the exact fixed-width form is accepted, because clocks are compared as text.
    pub fn parse(text: &str) -> Option<Hlc> {
        let mut parts = text.splitn(3, '-');
        let ms = digits(parts.next()?, 13)?;
        let counter = digits(parts.next()?, 5)?;
        let device_id = parts.next().filter(|d| !d.is_empty())?;
        Some(Hlc { ms, counter: counter as u32, device_id: device_id.into() })
    }

    /// The next clock for `device_id`: later than `last`, and not before `now_ms`.
    pub fn after(last: Option<&Hlc>, now_ms: i64, device_id: &str) -> Hlc {
        let now = now_ms.clamp(0, MAX_MS);
        let (ms, counter) = match last {
            Some(l) if l.ms >= now && l.counter >= MAX_COUNTER => (l.ms + 1, 0),
            Some(l) if l.ms >= now => (l.ms, l.counter + 1),
            _ => (now, 0),
        };
        Hlc { ms, counter, device_id: device_id.into() }
    }
}

fn digits(text: &str, width: usize) -> Option<i64> {
    (text.len() == width && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:013}-{:05}-{}", self.ms, self.counter, self.device_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_other_forms() {
        let text = "1735000000000-00007-a-b-c";
        let hlc = Hlc::parse(text).unwrap();
        assert_eq!((hlc.ms, hlc.counter, hlc.device_id.as_str()), (1735000000000, 7, "a-b-c"));
        assert_eq!(hlc.to_string(), text);
        for bad in ["", "1-2-d", "1735000000000-00007", "1735000000000-00007-", "+735000000000-00007-d"] {
            assert_eq!(Hlc::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn never_runs_backwards() {
        let a = Hlc::after(None, 1000, "d");
        let b = Hlc::after(Some(&a), 500, "d");
        let c = Hlc::after(Some(&b), 1000, "d");
        let d = Hlc::after(Some(&c), 1001, "d");
        assert!(a < b && b < c && c < d);
        assert!(a.to_string() < b.to_string() && c.to_string() < d.to_string());
        assert_eq!((d.ms, d.counter), (1001, 0));

        let full = Hlc { ms: 1000, counter: MAX_COUNTER, device_id: "d".into() };
        assert_eq!(Hlc::after(Some(&full), 1000, "d"), Hlc { ms: 1001, counter: 0, device_id: "d".into() });
    }
}
