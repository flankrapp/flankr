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
//! # Features
//!
//! None is on by default: with none, the crate does no I/O of its own and
//! needs no async runtime.
//!
//! - `tokio`: `runtime::Tokio`, a [`Runtime`] on tokio's TCP, Unix
//!   sockets and timers.
//! - `async-io`: `runtime::AsyncIo`, on `async-net` and `async-io`, for
//!   smol or async-std apps.
//! - `thread`: `Client`, [`Net`](net::Net) through [`drive()`] on a
//!   current-thread tokio runtime on a thread of its own, with
//!   `ClientConfig` and the device-name and socket-path defaults. It turns
//!   on `tokio`.
//!
//! # Writing a client
//!
//! A client implements [`net::Session`] for one connection's state, on
//! [`core::Core`], which says `hello`, keeps the link alive and routes the
//! daemon's answers back to the requests the session made. [`net::Net`]
//! keeps a session per paired remote (or the daemon's local socket while
//! none is paired), with the pairing, the reconnects and the remotes list.
//! An app runs it through [`drive()`] on a [`Runtime`], through `Client`
//! on a thread, or feeds its [`NetIn`](net::NetIn)s itself from an event
//! loop of its own.
//!
//! `examples/agents.rs` is such a client, on the `tokio` runtime: it lists
//! a daemon's agents with their status and its plugins, and calls a plugin
//! method.
//!
//! ```text
//! cargo run -p libflankr --features tokio --example agents -- \
//!     [--keys <dir>] [--socket <path>] [--watch] [--plugin <ns> <method> <params JSON>]
//! ```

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
