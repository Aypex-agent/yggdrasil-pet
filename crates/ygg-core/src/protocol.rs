use serde::{Deserialize, Serialize};

pub const MAX_DATAGRAM: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Idle,
    Thinking,
    MemoryRead,
    ToolExec,
    Complete,
    Error,
    Attention,
    Waiting,
    SessionEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    Huginn,
    Muninn,
    Ratatoskr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub v: u32,
    pub source: String,
    pub session: String,
    pub event: EventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug)]
pub enum ParseError {
    TooLarge(usize),
    Json(serde_json::Error),
    UnsupportedVersion(u32),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge(n) => write!(f, "datagram too large: {n} bytes (max {MAX_DATAGRAM})"),
            Self::Json(e) => write!(f, "invalid event: {e}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported protocol version {v}"),
        }
    }
}

impl std::error::Error for ParseError {}

pub fn parse_datagram(bytes: &[u8]) -> Result<Event, ParseError> {
    if bytes.len() > MAX_DATAGRAM {
        return Err(ParseError::TooLarge(bytes.len()));
    }
    let event: Event = serde_json::from_slice(bytes).map_err(ParseError::Json)?;
    if event.v != 1 {
        return Err(ParseError::UnsupportedVersion(event.v));
    }
    Ok(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_minimal() {
        let e = parse_datagram(br#"{"v":1,"source":"pi","session":"s","event":"thinking"}"#).unwrap();
        assert_eq!(e.event, EventKind::Thinking);
        assert_eq!(e.pid, None);
    }

    #[test]
    fn parse_ignores_unknown_fields() {
        let e = parse_datagram(br#"{"v":1,"source":"pi","session":"s","event":"idle","foo":1}"#);
        assert!(e.is_ok());
    }

    #[test]
    fn parse_rejects_unknown_event() {
        assert!(parse_datagram(br#"{"v":1,"source":"pi","session":"s","event":"dance"}"#).is_err());
    }

    #[test]
    fn parse_rejects_wrong_version() {
        assert!(parse_datagram(br#"{"v":2,"source":"pi","session":"s","event":"idle"}"#).is_err());
    }

    #[test]
    fn parse_rejects_oversize() {
        // Valid JSON, so only the size check can reject it.
        let head = br#"{"v":1,"source":"pi","session":"s","event":"idle","detail":""#;
        let mut b = head.to_vec();
        b.resize(MAX_DATAGRAM + 1 - 2, b'a');
        b.extend_from_slice(b"\"}");
        assert_eq!(b.len(), 4097);
        assert!(parse_datagram(&b).is_err());
    }

    #[test]
    fn parse_rejects_garbage() {
        assert!(parse_datagram(b"\xff\x00").is_err());
    }
}
