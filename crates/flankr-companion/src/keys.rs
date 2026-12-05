//! Key storage and the list of paired remotes: moved to libflankr's
//! `keys` (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 3).
//! The items public here before the move, and only those.

pub use libflankr::keys::{
    FileKeyStore, KeyStore, LEGACY_KEY_NAME, MAX_REMOTES, NICKNAME_MAX, RemoteId, RemoteInfo,
    Remotes, ServerRecord, base_hostname, decode_legacy_server, decode_remotes, encode_remotes,
    fingerprint_hex, migrated, nickname,
};
