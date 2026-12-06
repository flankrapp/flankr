//! `libflankr` — the client side of flankr, apart from voice and the
//! phone's screens (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md).
//!
//! A client of a flankr daemon pairs with it, keeps a connection to one or
//! more paired remotes, calls the daemon's methods and plugins over
//! `flankr.companion` version 1, and opens terminals and binary transfers.
//! This crate is that layer, moved out of `flankr-companion` so that a
//! client other than the phone app, such as an editor with a tree view,
//! can use it. The companion's turns, speech, dictation and agent view
//! stay in `flankr-companion`, on top of this crate.
//!
//! A client depends on `libflankr` alone: the crates it builds on are
//! re-exported under their own names.
//!
//! - [`libflankr_proto`]: the wire types of `flankr.companion` and the link.
//! - [`libflankr_term`]: the terminal mode's frames and screen.
//! - [`libflankr_blob`]: binary transfers over the link's kind 2.
//! - [`libhardline`]: the transport (keys, remotes, pairing input, dialing).
//!
//! Its own modules:
//!
//! - [`core`]: the connection's state, [`core::Core`].
//! - [`output`]: what a client's state asks its driver to do, [`Output`].
//! - [`blob`]: binary transfers, the client's half, [`blob::Blobs`].
//! - [`keys`]: the key store and the list of paired remotes.
//! - [`remote_state`]: what a client keeps per remote.
//! - [`scan`]: reading a pairing input (URL, bare string or QR code).
//! - [`terminal`]: the terminal mode's client half, [`terminal::Terminals`].
//! - [`net`]: the connections to every remote, sans-IO, [`net::Net`].
//! - [`mod@drive`]: [`Net`](net::Net) run over a [`Runtime`], [`drive()`].
//! - [`runtime`]: the runtimes, behind the features `tokio` and `async-io`.
//! - `client`: `Client`, the connections on a thread of their own, behind
//!   the feature `thread`.
//!
//! No feature is on by default: with none, the crate does no I/O of its
//! own and needs no async runtime.

pub use libflankr_blob;
pub use libflankr_proto;
pub use libflankr_term;
pub use libhardline;

pub mod blob;
#[cfg(feature = "thread")]
pub mod client;
pub mod core;
pub mod drive;
pub mod keys;
pub mod net;
pub mod output;
pub mod remote_state;
pub mod runtime;
pub mod scan;
pub mod terminal;

#[cfg(feature = "thread")]
pub use client::{Client, ClientConfig};
pub use drive::{ReadHalf, Runtime, Stream, WriteHalf, drive};
pub use output::Output;
