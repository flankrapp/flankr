//! A link message's kind and the whole message by its kind: no I/O, so
//! under `link-core` as well as `link`.

use super::{KIND_BINARY, KIND_JSON, KIND_TERMINAL};

/// A message's kind, as the high nibble of its frames' flag byte carries
/// it (see the [module](super) header). Open: later kinds are additive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// A JSON-RPC message ([`KIND_JSON`](super::KIND_JSON)).
    Json,
    /// A terminal frame ([`KIND_TERMINAL`](super::KIND_TERMINAL); plan
    /// 20261027_07, decision 3): its bytes are `libflankr_term`'s encoding.
    Terminal,
    /// A binary transfer message ([`KIND_BINARY`](super::KIND_BINARY); plan
    /// 20261028_05, decision 3.1): its bytes are `libflankr_blob`'s
    /// encoding.
    Binary,
}

impl Kind {
    /// The kind's nibble, before it is shifted into the flag byte's high
    /// half.
    pub fn nibble(self) -> u8 {
        match self {
            Kind::Json => KIND_JSON,
            Kind::Terminal => KIND_TERMINAL,
            Kind::Binary => KIND_BINARY,
        }
    }

    /// The kind a nibble names, if it is one this crate reads.
    pub fn from_nibble(nibble: u8) -> Option<Kind> {
        match nibble {
            KIND_JSON => Some(Kind::Json),
            KIND_TERMINAL => Some(Kind::Terminal),
            KIND_BINARY => Some(Kind::Binary),
            _ => None,
        }
    }
}

/// One whole message as `LinkStream::recv` returns it, by its kind.
/// Open: later kinds are additive.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Message {
    /// A JSON-RPC message: what `LinkStream::recv_message` returns.
    Json(Vec<u8>),
    /// A terminal frame.
    Terminal(Vec<u8>),
    /// A binary transfer message (plan 20261028_05).
    Binary(Vec<u8>),
}

impl Message {
    pub fn kind(&self) -> Kind {
        match self {
            Message::Json(_) => Kind::Json,
            Message::Terminal(_) => Kind::Terminal,
            Message::Binary(_) => Kind::Binary,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        match self {
            Message::Json(b) | Message::Terminal(b) | Message::Binary(b) => b,
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        match self {
            Message::Json(b) | Message::Terminal(b) | Message::Binary(b) => b,
        }
    }

    #[cfg(feature = "link")]
    pub(super) fn new(kind: Kind, bytes: Vec<u8>) -> Message {
        match kind {
            Kind::Json => Message::Json(bytes),
            Kind::Terminal => Message::Terminal(bytes),
            Kind::Binary => Message::Binary(bytes),
        }
    }
}
