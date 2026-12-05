//! What a client keeps per remote. So far only [`LastSession`], which a
//! [`RemoteInfo`](crate::keys::RemoteInfo) row carries
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, decision 7 and
//! step 3); the store of each remote's `state.redb` comes here in step 4.

/// The session last open on a remote (plan 20261024_02, the 2026-10-30
/// 15:20 EDT amendment, item 3): its pane, and when it was last shown, in
/// Unix seconds. Added in 0.7.3.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LastSession {
    pub pane_id: String,
    pub shown: u64,
}
