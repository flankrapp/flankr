//! What a client's state asks its driver to do
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, decision 10).

use libflankr_proto::{Notification, Request};

use crate::keys::RemoteId;

/// What the driver must do, with `E` the client's own events.
#[derive(Debug, Clone, PartialEq)]
pub enum Output<E> {
    /// Give this event to the app.
    Event(E),
    /// Send this request to the daemon.
    Send(Request),
    /// Close the connection, for this reason, and reconnect later.
    Close(String),
    /// Remove the active remote `id`: close the connection, delete its
    /// state directory, key and record, and tell the app with `daemon`
    /// (plan 20261028_01, decision 22).
    Remove { id: RemoteId, daemon: bool },
    /// Offline: connect again now, not after the backoff (a refresh).
    Reconnect,
    /// Send this notification to the daemon (`terminal.ack`).
    Notify(Notification),
}
