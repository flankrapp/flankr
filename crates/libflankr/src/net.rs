//! The connections, sans-IO: [`Net`] is the state machine that keeps a
//! link to each paired remote (or the daemon's local socket while none is
//! paired), with a [`Session`] for each, and does no I/O of its own. It
//! takes [`NetIn`]s and gives [`NetOut`]s
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, the 2026-12-05
//! 19:11 EST amendment, items 1 and 2).
//!
//! What it holds is what flankr-companion's `net` thread holds today, less
//! the I/O: the remotes list ([`Remotes`], kept in the [`KeyStore`]), one
//! link per listed remote with its session and its `state.redb`
//! ([`RemoteStore`]), and which remote is in front. Its inputs from the
//! app go where the session's [`Session::route`] says: [`Net`]'s own
//! ([`NetInput`]), one remote's link, the active one's, or every link's,
//! with the latest of each kept key given again to the links that come
//! later. The active remote's link is in front; the others are in the
//! daemon's background mode, and their events reach the app as
//! [`Session::in_background`] tags them.
//!
//! The clock is the driver's: [`NetIn::Tick`] gives the time, and
//! [`NetOut::WakeAt`] says when the next one is due. Each input and message
//! is given to its session after the clock, and every [`TICK`] each
//! session is told the time.
//!
//! **The connections.** A link to a remote is flankr link: [`NetOut::Dial`]
//! to each of its addresses in turn, and libhardline's sans-IO
//! [`Connection`] does the `IK` handshake with this phone's key for it,
//! carrying the session's `hello`. Each dial has [`CONNECT_TIMEOUT`] and
//! each handshake [`HANDSHAKE_TIMEOUT`], kept with [`NetOut::WakeAt`];
//! one that runs out moves to the next address. The local socket carries
//! JSON-RPC lines, `hello` first, at most [`MAX_LINE`] bytes each. A link
//! that fails or closes is dialed again after its backoff (from
//! [`NetConfig::backoff_initial`], doubling up to
//! [`NetConfig::backoff_max`]), from the start once it had said hello; a session's
//! [`Output::Close`] (a ping gone unanswered) closes it, and
//! [`Output::Reconnect`] dials at once.
//!
//! Each open connection's writes go one at a time, from two queues
//! (decision 4.5): control (JSON-RPC and every kind-2
//! message but CHUNK) and bulk (CHUNKs). The next [`NetOut::Write`] is given
//! only once the last one's [`NetIn::Written`] came, from control while it
//! has any and else one CHUNK, so a JSON-RPC message waits at most one
//! CHUNK; each CHUNK written is reported to the session
//! ([`Session::binary_written`]).
//!
//! The bytes over the connections, both ways, are counted
//! ([`Net::link_bytes`]): a socket line with its newline, a link message's
//! plaintext without the Noise framing; `hello` in the handshake is not.
//!
//! **Beside the links** ([`RemoteKey::Attempt`]): pairing, as a pairing
//! request over `NK` or the device-code fallback's probe; the check of a
//! listed remote's new addresses; and the revoke probe, which asks a
//! remote that is not in use to forget this phone before it is removed
//! here. Each is a sub-machine on libhardline's sans-IO `PairRequest` or
//! [`Connection`], with its timeouts through [`NetOut::WakeAt`].

mod pair;

/// The backoff between connection attempts.
pub use libhardline::Backoff;
pub use pair::{CHECK_TIMEOUT, PAIRING_RETRY, PAIRING_WINDOW, RESULT_GRACE, REVOKE_TIMEOUT};

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use libflankr_proto::Incoming;
use libflankr_proto::common::AgentInfo;
use libflankr_proto::link::{FLANKR_PROFILE, KIND_BINARY, KIND_JSON, KIND_TERMINAL, Message};
use libhardline::{CloseReason, Connection, Event as LinkEvent, Output as LinkOutput, StaticKey};

use crate::Output;
use crate::keys::{KeyStore, RemoteId, RemoteInfo, Remotes};
use crate::remote_state::{LastSession, RemoteStore};
use crate::terminal::Terminals;

/// How often each session is told the time.
pub const TICK: Duration = Duration::from_millis(250);

/// The longest line read from the daemon's socket (the daemon's own limit).
/// The link has the same limit on its messages.
pub const MAX_LINE: usize = 1 << 20;

/// How long a [`NetOut::Dial`] of one address may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a link handshake may take (as the daemon's, CHANGES.md 18:24).
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// One link's client: what [`Net`] drives for each daemon it keeps a
/// connection to. `Net` owns the connections, the remotes and pairing; the
/// session owns what is said on its connection. Each method gives the
/// outputs to carry out, in order.
pub trait Session: Sized + Send + 'static {
    /// What the app sends, routed by [`Session::route`].
    type Input: Clone + std::fmt::Debug + Send + 'static;
    /// What the app is given, [`Net`]'s own among them.
    type Event: From<NetEvent> + Send + 'static;
    /// What each link's session is made with, beside [`NetConfig`].
    type Config: Send + 'static;

    /// A session for one link: `client` is the name it gives in `hello`,
    /// `terminals` the terminals it keeps, and `preview_cache` the folder
    /// for the files fetched over the link.
    fn new(
        client: &str,
        config: &Self::Config,
        terminals: Arc<Terminals>,
        preview_cache: PathBuf,
    ) -> Self;

    /// Which link `input` goes to.
    fn route(input: Self::Input) -> Route<Self::Input>;

    /// The events that refuse `input` when it is sent to a remote that is
    /// not in use, or `None` to give it (plugins act on the remote in use
    /// only: plan 20261028_04, 3.10 item 3).
    fn refuse_inactive(input: &Self::Input) -> Option<Vec<Self::Event>>;

    /// `event` of the link to `remote`, which is not in use, as the app is
    /// given it.
    fn in_background(remote: RemoteId, event: Self::Event) -> Self::Event;

    /// An input from the app.
    fn input(&mut self, input: Self::Input) -> Vec<Output<Self::Event>>;

    /// The clock: `now` is the time of [`NetIn::Tick`]'s monotonic clock.
    /// Given before each input and message, and every [`TICK`].
    fn tick(&mut self, now: Duration) -> Vec<Output<Self::Event>>;

    /// The time of day may have moved: read it, if the session uses it.
    /// Called before each [`tick`](Session::tick), and before each
    /// terminal frame.
    fn wall_clock(&mut self) {}

    /// The link is in the daemon's background mode, or leaves it.
    fn background(&mut self, on: bool) -> Vec<Output<Self::Event>>;

    /// This link's remote is to be removed: ask its daemon to forget this
    /// phone (`link.unpair`), then give [`Output::Remove`].
    fn remove(&mut self, id: RemoteId) -> Vec<Output<Self::Event>>;

    /// A connection is being made: the first [`Output::Send`] is the
    /// `hello`.
    fn connected(&mut self) -> Vec<Output<Self::Event>>;

    /// The connection closed or could not be made; the next attempt is in
    /// `retry_in_ms`.
    fn disconnected(&mut self, retry_in_ms: u32) -> Vec<Output<Self::Event>>;

    /// A JSON-RPC message from the daemon.
    fn incoming(&mut self, message: Incoming) -> Vec<Output<Self::Event>>;

    /// A message of the link's terminal kind.
    fn terminal_frame(&mut self, frame: &[u8]) -> Vec<Output<Self::Event>>;

    /// A message of the link's binary kind (kind 2).
    fn binary(&mut self, bytes: &[u8]) -> Vec<Output<Self::Event>>;

    /// The writer wrote one of `transfer`'s CHUNKs.
    fn binary_written(&mut self, transfer: u32) -> Vec<Output<Self::Event>>;

    /// The kind-2 messages to send, each with `Some(transfer)` when it is a
    /// CHUNK.
    fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)>;

    /// The terminals this session keeps.
    fn terminals(&self) -> &Arc<Terminals>;

    /// Trades the terminals of `self` and `other`, contents and all: the
    /// app's move to the link coming in front.
    fn trade_terminals(&mut self, other: &mut Self);

    /// `hello` was answered on the open connection.
    fn online(&self) -> bool;

    /// The session `hello` continues, kept in the remote's record.
    fn session_id(&self) -> Option<&str>;

    /// Sets the session `hello` continues, from the remote's record.
    fn set_session_id(&mut self, session_id: Option<String>);

    /// What the session holds, given to the app as it stands when its link
    /// comes in front.
    fn replay(&self) -> Vec<Self::Event> {
        Vec::new()
    }

    /// The link goes out of use (another comes in front).
    fn leave_foreground(&mut self) -> Vec<Output<Self::Event>> {
        Vec::new()
    }

    /// The agent list kept in the remote's `state.redb` from the last run,
    /// shown at once.
    fn restore_agents(&mut self, agents: Vec<AgentInfo>) -> Vec<Output<Self::Event>> {
        let _ = agents;
        Vec::new()
    }

    /// A new agent list from the daemon, to keep in the remote's
    /// `state.redb`.
    fn take_new_list(&mut self) -> Option<Vec<AgentInfo>> {
        None
    }

    /// Whether the session's agent list lists `pane_id`.
    fn lists(&self, pane_id: &str) -> bool {
        let _ = pane_id;
        false
    }

    /// Restores what the session keeps of its own in the remote's
    /// `state.redb`: the outputs to show it, or `None` if nothing was kept.
    fn restore_view(&mut self, store: &RemoteStore) -> Option<Vec<Output<Self::Event>>> {
        let _ = store;
        None
    }

    /// Keeps what the session has to keep of its own in the remote's
    /// `state.redb` (none for the local socket), dated `unix` (seconds
    /// since the Unix epoch). Called after each input.
    fn keep_view(&mut self, store: Option<&RemoteStore>, unix: u64) {
        let _ = (store, unix);
    }

    /// The session last open, to keep in the remote's `state.redb` and
    /// show in [`RemoteInfo::last_session`]: `Some(None)` when none is.
    fn take_last_session(&mut self) -> Option<Option<String>> {
        None
    }
}

/// Which link an input goes to ([`Session::route`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route<I> {
    /// `Net`'s own.
    Net(NetInput),
    /// One remote's link.
    Remote(RemoteId, I),
    /// The active remote's link.
    Active(I),
    /// As Active, and given again to each link that comes in front later:
    /// the latest input of this key.
    ActiveKept(&'static str, I),
    /// Every link.
    All(I),
    /// As All, and given to each link made later: the latest input of this
    /// key.
    AllKept(&'static str, I),
}

/// [`Net`]'s own inputs: pairing, the remotes and the app's
/// backgrounding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetInput {
    /// What `flankr pair` shows: the pairing URL, the bare `flankr1…`
    /// string, or the QR code's `data:image/png;base64,` URL.
    Pair(String),
    /// Ends the pairing in progress, deleting its key.
    CancelPairing,
    /// Removes the remote in use; with none, gives
    /// [`NetEvent::Unpaired`].
    Unpair,
    /// Removes this remote.
    RemoveRemote(RemoteId),
    /// Sets or clears a remote's nickname.
    SetNickname {
        id: RemoteId,
        nickname: Option<String>,
    },
    /// Keeps a remote's collapsed drawer groups.
    SetCollapsedWorkspaces {
        id: RemoteId,
        workspaces: Vec<String>,
    },
    /// Brings this remote's link in front.
    SwitchRemote(RemoteId),
    /// The app went into the background, or came back.
    Background(bool),
}

/// The device-code fallback of a pairing ([`NetEvent::PairingWords`]): for
/// a phone that cannot reach the daemon directly (plan 20261028_01, the
/// 14:37 EDT amendment, item 2). The pairing screen keeps it in Details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCodeFallback {
    /// This phone's device code, `flankrkey1…`, to paste into
    /// `flankr pair` (with a Copy button).
    pub code: String,
    /// The remote is already in the list and this phone's key for it was
    /// lost, so this is a new key. The daemon still lists the old one under
    /// this device's name, and adds this code only with
    /// `flankr pair --replace` (the 14:37 EDT amendment, item 4).
    pub replace: bool,
}

/// [`Net`]'s own events: pairing and the remotes. Each is the session's
/// event of the same name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetEvent {
    /// The pairing request is held by the daemon, or the device-code
    /// fallback began: the words to compare with `flankr pair`'s.
    PairingWords {
        /// The daemon's name, from the pairing link.
        server: String,
        /// The daemon's `host:port`: the one that answered the request, or
        /// in the fallback the link's first.
        address: String,
        /// The six pairing words. `None` only in the fallback for a link
        /// without an offer.
        words: Option<String>,
        /// The daemon's fingerprint as six words.
        fingerprint: String,
        /// The whole fingerprint as 64 lower-case hex digits.
        fingerprint_hex: String,
        /// The seconds the offer had left when the daemon accepted the
        /// request; `None` in the fallback.
        expires_in_secs: Option<u16>,
        /// The device-code fallback, if this is it.
        fallback: Option<DeviceCodeFallback>,
    },
    /// The daemon added this phone's key; `name` is the name this device
    /// asked to be paired as.
    Paired { name: String },
    /// A pairing ended without adding the remote, and why.
    PairFailed(String),
    /// A pairing link had only loopback addresses, which name this device
    /// ([`NetConfig::loopback_pairing`] off).
    PairLocalOnly { server: String },
    /// A pairing request opened no TCP connection to any of `addresses`.
    PairUnreachable {
        server: String,
        addresses: Vec<String>,
    },
    /// No remote is paired any more; `daemon`: the last one's daemon
    /// answered that it forgot this phone.
    Unpaired { daemon: bool },
    /// The paired remotes, given when they change.
    Remotes(Vec<RemoteInfo>),
    /// A remote was removed; `daemon`: its daemon answered that it forgot
    /// this phone.
    RemoteRemoved {
        id: RemoteId,
        name: String,
        daemon: bool,
    },
    /// A pairing named a remote already in the list: its name and
    /// addresses were refreshed.
    RemoteUpdated { id: RemoteId, name: String },
    /// Something `Net` could not do.
    Error(String),
}

/// Which connection a [`NetIn`] or [`NetOut`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RemoteKey {
    /// The daemon's local socket, used while no remote is listed.
    Local,
    /// A listed remote, over flankr link.
    Remote(RemoteId),
    /// A pairing, probe, check or revoke beside the links.
    Attempt(u64),
}

/// Where a [`NetOut::Dial`] connects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dial {
    /// The daemon's Unix socket.
    Unix(PathBuf),
    /// A TCP `host:port`.
    Tcp(String),
}

/// What the driver tells [`Net`].
pub enum NetIn<S: Session> {
    /// An input from the app.
    Input(S::Input),
    /// The last [`NetOut::Dial`] for `remote` connected.
    Dialed { remote: RemoteKey },
    /// The last [`NetOut::Dial`] for `remote` reached nothing.
    DialFailed { remote: RemoteKey, error: String },
    /// Bytes read from the connection.
    Bytes { remote: RemoteKey, bytes: Vec<u8> },
    /// A [`NetOut::Write`] was written.
    Written {
        remote: RemoteKey,
        transfer: Option<u32>,
    },
    /// The connection closed.
    Closed { remote: RemoteKey },
    /// The time: `now` on a monotonic clock that started with the driver,
    /// and `unix`, the seconds since the Unix epoch, for what is kept with
    /// a date.
    Tick { now: Duration, unix: u64 },
}

/// What [`Net`] asks of the driver, in order. A remote has at most one
/// connection: a [`Dial`](NetOut::Dial) or [`Close`](NetOut::Close) ends
/// the one it had, and nothing more is given of that one.
pub enum NetOut<S: Session> {
    /// Connect `remote` to `to` (in place of any connection it has), then
    /// give [`NetIn::Dialed`] or [`NetIn::DialFailed`], and then what it
    /// reads ([`NetIn::Bytes`]) and its end ([`NetIn::Closed`]).
    Dial { remote: RemoteKey, to: Dial },
    /// Write `bytes` on `remote`'s connection, then give
    /// [`NetIn::Written`] with `transfer`; a write that fails is the
    /// connection's end ([`NetIn::Closed`]).
    Write {
        remote: RemoteKey,
        bytes: Vec<u8>,
        transfer: Option<u32>,
    },
    /// Close `remote`'s connection.
    Close { remote: RemoteKey },
    /// Give [`NetIn::Tick`] no later than this.
    WakeAt(Duration),
    /// An event for the app.
    Event(S::Event),
}

/// How [`Net`] runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetConfig {
    /// The name the client gives in `hello`.
    pub client: String,
    /// The name the device asks to be paired as, in its device code.
    pub device_name: String,
    /// The daemon's socket, used while no server is paired.
    pub socket: PathBuf,
    /// The first delay before reconnecting, doubled after each failure.
    pub backoff_initial: Duration,
    /// The longest delay before reconnecting.
    pub backoff_max: Duration,
    /// The app's data directory, where each remote's state lives in
    /// `remotes/<id>/state.redb` ([`RemoteStore`]). `None`: no state is
    /// kept.
    pub data_dir: Option<PathBuf>,
    /// How long the device-code fallback waits for its code to be added.
    pub pairing_window: Duration,
    /// The app's cache directory: files fetched over the link are kept in
    /// its `libmobile-share/`. `None`: `data_dir`'s `cache/`, else the
    /// system's temp folder.
    pub cache_dir: Option<PathBuf>,
    /// Whether a pairing link's loopback addresses can reach its daemon:
    /// `false` on a phone, where they name the phone itself.
    pub loopback_pairing: bool,
}

impl NetConfig {
    /// Where the preview cache's `libmobile-share/` goes: `cache_dir`,
    /// else `data_dir`'s `cache/`, else the system's temp folder.
    fn preview_cache_dir(&self) -> PathBuf {
        self.cache_dir
            .clone()
            .or_else(|| self.data_dir.as_ref().map(|d| d.join("cache")))
            .unwrap_or_else(|| std::env::temp_dir().join("flankr-companion"))
    }
}

/// Which daemon a link is to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkKey {
    /// The daemon's local socket, used while no remote is listed.
    Local,
    /// A listed remote, over flankr link.
    Remote(RemoteId),
}

/// One daemon's connection and the session it drives.
struct LinkSlot<S: Session> {
    key: LinkKey,
    state: S,
    /// The remote's `state.redb`, open while it is listed.
    remote_state: Option<RemoteStore>,
    /// The session last open on it, as kept there (plan 20261024_02, the
    /// 2026-10-30 15:20 EDT amendment, item 3).
    last_session: Option<LastSession>,
    /// The workspaces collapsed in its drawer, as kept there (plan
    /// 20261103_02, decision 3.4).
    collapsed: Vec<String>,
    backoff: libhardline::Backoff,
    conn: LinkConn,
    /// The writes given on the connection and not yet written, in order:
    /// the bytes each counts and its transfer, or `None` for the link's
    /// own (its handshake).
    writes: VecDeque<Option<(u64, Option<u32>)>>,
}

/// Where a link's connection stands.
enum LinkConn {
    /// Not connected: the next attempt is at this time.
    Waiting(Duration),
    /// The local socket is being dialed: `hello` is sent once it is open.
    Dialing { hello: Vec<u8> },
    /// The link is being dialed and its handshake made, to `address`, by
    /// `deadline`.
    Linking {
        conn: Box<Connection>,
        address: String,
        deadline: Duration,
    },
    /// Connected.
    Open(Box<Open>),
}

/// An open connection: the link or the local socket, and its writes.
struct Open {
    wire: Wire,
    /// JSON-RPC and kind-2 messages but CHUNKs, first.
    control: VecDeque<Control>,
    /// CHUNKs, with their transfers.
    bulk: VecDeque<(Vec<u8>, u32)>,
}

enum Wire {
    /// The local socket, and what was read of a line.
    Socket { line: Vec<u8> },
    /// The link.
    Link(Box<Connection>),
}

/// A message on the control queue.
enum Control {
    Json(Vec<u8>),
    Binary(Vec<u8>),
}

impl Open {
    fn new(wire: Wire) -> Open {
        Open {
            wire,
            control: VecDeque::new(),
            bulk: VecDeque::new(),
        }
    }
}

impl<S: Session> LinkSlot<S> {
    /// An attempt or a connection is under way.
    fn busy(&self) -> bool {
        !matches!(self.conn, LinkConn::Waiting(_))
    }
}

impl LinkKey {
    fn remote(self) -> RemoteKey {
        match self {
            LinkKey::Local => RemoteKey::Local,
            LinkKey::Remote(id) => RemoteKey::Remote(id),
        }
    }

    fn of(remote: RemoteKey) -> Option<LinkKey> {
        match remote {
            RemoteKey::Local => Some(LinkKey::Local),
            RemoteKey::Remote(id) => Some(LinkKey::Remote(id)),
            RemoteKey::Attempt(_) => None,
        }
    }
}

/// The connections, sans-IO (see the [module](self)).
pub struct Net<S: Session> {
    config: NetConfig,
    /// What each link's session is made with.
    session: S::Config,
    keys: Box<dyn KeyStore>,
    /// The paired remotes, as last read or written.
    remotes: Remotes,
    /// One link per listed remote, or the local socket's while none is
    /// listed (plan 20261028_03, the 18:51 EDT amendment).
    links: Vec<LinkSlot<S>>,
    /// The terminals the app reads: held by the active link's session.
    terminals: Arc<Terminals>,
    /// Outputs still to be carried out, by link, in order.
    pending: VecDeque<(LinkKey, Vec<Output<S::Event>>)>,
    /// The app is in the background ([`NetInput::Background`]): so is
    /// every link.
    app_background: bool,
    /// The latest input of each [`Route::AllKept`] key, for links made
    /// later.
    kept_all: Vec<(&'static str, S::Input)>,
    /// The latest input of each [`Route::ActiveKept`] key, for links that
    /// come in front later.
    kept_active: Vec<(&'static str, S::Input)>,
    /// Remotes whose removal has begun.
    removing: Vec<RemoteId>,
    /// Remotes asked to forget this phone, with whether the daemon
    /// answered, to remove once the input that asked is carried out.
    revoked: VecDeque<(RemoteId, bool)>,
    /// The rows last given as [`NetEvent::Remotes`].
    shown: Option<Vec<RemoteInfo>>,
    /// The time of the latest [`NetIn::Tick`].
    now: Duration,
    /// Its Unix seconds.
    unix: u64,
    /// When the sessions are next told the time.
    next_tick: Duration,
    /// What is to be given to the driver.
    out: Vec<NetOut<S>>,
    /// The bytes over the connections so far, shared with whatever reads
    /// them from another thread ([`Client`](crate::client::Client)).
    bytes: Arc<AtomicU64>,
    /// Pairing, the address checks and the revoke probes.
    attempts: pair::Attempts,
}

impl<S: Session> Net<S> {
    /// The machine, with no link yet: [`start`](Self::start) reads the
    /// remotes and makes them. Each link's session is made with `session`.
    pub fn new(config: NetConfig, session: S::Config, keys: Box<dyn KeyStore>) -> Self {
        Net {
            config,
            session,
            keys,
            remotes: Remotes::default(),
            links: Vec::new(),
            terminals: Arc::new(Terminals::default()),
            pending: VecDeque::new(),
            app_background: false,
            kept_all: Vec::new(),
            kept_active: Vec::new(),
            removing: Vec::new(),
            revoked: VecDeque::new(),
            shown: None,
            now: Duration::ZERO,
            unix: 0,
            next_tick: Duration::ZERO,
            out: Vec::new(),
            bytes: Arc::new(AtomicU64::new(0)),
            attempts: pair::Attempts::default(),
        }
    }

    /// The bytes sent to and received from the daemons so far, over every
    /// connection: each socket line with its newline, each link message's
    /// plaintext (CHANGES.md, 2026-10-24 12:59 EDT, item 3, "n MB this
    /// session").
    pub fn link_bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// The count [`link_bytes`](Self::link_bytes) reads, for another
    /// thread to read.
    #[cfg_attr(not(feature = "thread"), allow(dead_code))]
    pub(crate) fn byte_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.bytes)
    }

    fn count(&self, bytes: u64) {
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// The terminals the app reads (plan 20261027_07, step 4): held by the
    /// session in front, read from any thread.
    pub fn terminals(&self) -> &Arc<Terminals> {
        &self.terminals
    }

    /// Reads the remotes and makes their links, at `now` and `unix` (as
    /// [`NetIn::Tick`] gives them).
    pub fn start(&mut self, now: Duration, unix: u64) -> Vec<NetOut<S>> {
        self.now = now;
        self.unix = unix;
        self.load_remotes();
        self.finish()
    }

    /// Takes one input; gives what to do, in order.
    pub fn handle(&mut self, input: NetIn<S>) -> Vec<NetOut<S>> {
        match input {
            NetIn::Input(input) => self.on_input(input),
            NetIn::Tick { now, unix } => {
                self.now = self.now.max(now);
                self.unix = unix;
                self.timeouts();
                self.attempt_timeouts();
                // As an interval that is delayed when it falls behind.
                if self.now >= self.next_tick {
                    self.next_tick = self.now + TICK;
                    self.tick_all();
                }
            }
            NetIn::Dialed {
                remote: RemoteKey::Attempt(token),
            } => self.attempt_in(token, pair::AttemptIn::Dialed(Ok(()))),
            NetIn::DialFailed {
                remote: RemoteKey::Attempt(token),
                error,
            } => self.attempt_in(token, pair::AttemptIn::Dialed(Err(error))),
            NetIn::Bytes {
                remote: RemoteKey::Attempt(token),
                bytes,
            } => self.attempt_in(token, pair::AttemptIn::Bytes(bytes)),
            NetIn::Closed {
                remote: RemoteKey::Attempt(token),
            } => self.attempt_in(token, pair::AttemptIn::Closed),
            NetIn::Dialed { remote } => {
                if let Some(key) = LinkKey::of(remote) {
                    self.dialed(key, Ok(()));
                }
            }
            NetIn::DialFailed { remote, error } => {
                if let Some(key) = LinkKey::of(remote) {
                    self.dialed(key, Err(error));
                }
            }
            NetIn::Bytes { remote, bytes } => {
                if let Some(key) = LinkKey::of(remote) {
                    self.read(key, &bytes);
                }
            }
            NetIn::Written { remote, transfer } => {
                if let Some(key) = LinkKey::of(remote) {
                    self.written(key, transfer);
                }
            }
            NetIn::Closed { remote } => {
                if let Some(key) = LinkKey::of(remote) {
                    self.closed(key);
                }
            }
        }
        self.finish()
    }

    /// Carries out what is pending and shows the remotes, as each turn of
    /// the old thread's loop ended; then the removals the turn asked for,
    /// as the next turns did; then when to wake.
    fn finish(&mut self) -> Vec<NetOut<S>> {
        self.flush();
        self.show_remotes();
        while let Some((id, daemon)) = self.revoked.pop_front() {
            self.finish_remove(id, daemon);
            self.flush();
            self.show_remotes();
        }
        // The links whose attempt is due, as the old loop's wake did.
        if self.start_due() {
            self.flush();
            self.show_remotes();
        }
        let wake = self
            .links
            .iter()
            .filter_map(|l| match &l.conn {
                LinkConn::Waiting(at) => Some(*at),
                LinkConn::Linking { deadline, .. } => Some(*deadline),
                _ => None,
            })
            .chain(self.attempts.next())
            .fold(self.next_tick, Duration::min);
        self.out.push(NetOut::WakeAt(wake));
        std::mem::take(&mut self.out)
    }

    /// Connects `key`'s link now, its backoff started over (a refresh).
    fn reconnect_now(&mut self, key: LinkKey) {
        let now = self.now;
        if let Some(slot) = self.slot_mut(key)
            && !slot.busy()
        {
            slot.backoff.reset();
            slot.conn = LinkConn::Waiting(now);
        }
    }

    /// Reads the list (migrating the old single record), moves the data
    /// plan's app-wide store in, sweeps state directories no remote lists,
    /// makes a link (and opens the state) for each remote, and gives
    /// [`NetEvent::Remotes`].
    fn load_remotes(&mut self) {
        match self.keys.remotes() {
            Ok(remotes) => self.remotes = remotes,
            Err(e) => {
                log::error!("keys: {e}");
                self.emit(NetEvent::Error(format!("reading the paired remotes: {e}")));
            }
        }
        if let Some(dir) = self.config.data_dir.clone() {
            if let Err(e) = RemoteStore::adopt_sessions(&dir, self.remotes.active_record()) {
                log::warn!("state: {e}");
            }
            RemoteStore::sweep(&dir, &self.remotes);
        }
        self.add_links();
        self.show_remotes();
    }

    /// The links there should be: one per listed remote, or the local
    /// socket's while none is listed.
    fn wanted(&self) -> Vec<LinkKey> {
        if self.remotes.list.is_empty() {
            vec![LinkKey::Local]
        } else {
            self.remotes
                .list
                .iter()
                .map(|r| LinkKey::Remote(r.id))
                .collect()
        }
    }

    /// The link the app is using: the active remote's, or the local
    /// socket's while none is listed.
    fn active_key(&self) -> Option<LinkKey> {
        if self.remotes.list.is_empty() {
            Some(LinkKey::Local)
        } else {
            self.remotes.active.map(LinkKey::Remote)
        }
    }

    fn is_active(&self, key: LinkKey) -> bool {
        self.active_key() == Some(key)
    }

    fn index(&self, key: LinkKey) -> Option<usize> {
        self.links.iter().position(|l| l.key == key)
    }

    fn slot_mut(&mut self, key: LinkKey) -> Option<&mut LinkSlot<S>> {
        self.links.iter_mut().find(|l| l.key == key)
    }

    /// Makes the links that are wanted and missing, each connecting at
    /// once: in the background unless it is the active one and the app is
    /// in front. The first, made while no state holds the app's terminals,
    /// is given them if it is the active one.
    fn add_links(&mut self) {
        for key in self.wanted() {
            if self.index(key).is_some() {
                continue;
            }
            let holder = self
                .links
                .iter()
                .any(|l| Arc::ptr_eq(l.state.terminals(), &self.terminals));
            let terminals = if !holder && self.is_active(key) {
                Arc::clone(&self.terminals)
            } else {
                Arc::default()
            };
            let mut state = S::new(
                &self.config.client,
                &self.session,
                terminals,
                self.config.preview_cache_dir(),
            );
            for (_, input) in &self.kept_all {
                state.input(input.clone());
            }
            let background = self.app_background || !self.is_active(key);
            state.background(background);
            let remote_state = match key {
                LinkKey::Remote(id) => self.open_state(id),
                LinkKey::Local => None,
            };
            // The list kept from the last run shows at once (plan
            // 20261028_03, the 2026-10-30 13:15 EDT amendment).
            let kept = remote_state.as_ref().and_then(|r| match r.agents() {
                Ok(list) => list,
                Err(e) => {
                    log::warn!("state: reading the kept agent list: {e}");
                    None
                }
            });
            if let Some(list) = kept {
                log::info!("links: {} kept agent(s) shown", list.len());
                let outputs = state.restore_agents(list);
                self.pending.push_back((key, outputs));
            }
            // The last session's view, shown at once when it is opened, and
            // which session that was (plan 20261023_03 and plan 20261024_02,
            // their 2026-10-30 15:20 EDT amendments).
            let view = remote_state.as_ref().and_then(|r| state.restore_view(r));
            if let Some(outputs) = view {
                self.pending.push_back((key, outputs));
            }
            let last_session = remote_state.as_ref().and_then(|r| match r.last_session() {
                Ok(last) => last,
                Err(e) => {
                    log::warn!("state: reading the last session: {e}");
                    None
                }
            });
            let collapsed = remote_state
                .as_ref()
                .map(|r| {
                    r.collapsed_workspaces().unwrap_or_else(|e| {
                        log::warn!("state: reading the collapsed workspaces: {e}");
                        Vec::new()
                    })
                })
                .unwrap_or_default();
            log::info!(
                "links: {}",
                match key {
                    LinkKey::Local => "the local socket".to_string(),
                    LinkKey::Remote(id) => format!(
                        "{id}{}",
                        if background {
                            ", in the background"
                        } else {
                            ""
                        }
                    ),
                }
            );
            self.links.push(LinkSlot {
                key,
                state,
                remote_state,
                last_session,
                collapsed,
                backoff: libhardline::Backoff::new(
                    self.config.backoff_initial,
                    self.config.backoff_max,
                ),
                conn: LinkConn::Waiting(self.now),
                writes: VecDeque::new(),
            });
        }
    }

    /// Closes the links no longer wanted, and their states.
    fn drop_links(&mut self) {
        let wanted = self.wanted();
        let out = &mut self.out;
        self.links.retain(|l| {
            let keep = wanted.contains(&l.key);
            if !keep && l.busy() {
                out.push(NetOut::Close {
                    remote: l.key.remote(),
                });
            }
            keep
        });
    }

    /// Keeps what `key`'s state has to keep of its agent view in its
    /// `state.redb`: the view, and the last session (plan 20261023_03 and
    /// plan 20261024_02, their 2026-10-30 15:20 EDT amendments).
    fn keep_view(&mut self, key: LinkKey) {
        let unix = self.unix;
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        slot.state.keep_view(slot.remote_state.as_ref(), unix);
        if let Some(last) = slot.state.take_last_session() {
            let last = last.map(|pane_id| LastSession {
                pane_id,
                shown: unix,
            });
            if let Some(r) = &slot.remote_state
                && let Err(e) = r.set_last_session(last.as_ref())
            {
                log::warn!("state: keeping the last session: {e}");
            }
            slot.last_session = last;
        }
    }

    /// Opens `id`'s `state.redb`.
    fn open_state(&self, id: RemoteId) -> Option<RemoteStore> {
        let dir = self.config.data_dir.as_deref()?;
        let remote = self.remotes.get(id)?;
        match RemoteStore::open(dir, remote) {
            Ok(state) => Some(state),
            Err(e) => {
                log::warn!("state: opening {}'s: {e}", remote.name);
                None
            }
        }
    }

    /// Moves the app's terminals to `key`'s state from the state holding
    /// them, each keeping its own daemon's terminal mode.
    fn give_terminals(&mut self, key: LinkKey) {
        let Some(to) = self.index(key) else {
            return;
        };
        let Some(from) = self
            .links
            .iter()
            .position(|l| Arc::ptr_eq(l.state.terminals(), &self.terminals))
        else {
            return;
        };
        if from == to {
            return;
        }
        let (a, b) = if from < to {
            let (left, right) = self.links.split_at_mut(to);
            (&mut left[from].state, &mut right[0].state)
        } else {
            let (left, right) = self.links.split_at_mut(from);
            (&mut right[0].state, &mut left[to].state)
        };
        a.trade_terminals(b);
    }

    /// Brings `key`'s link in front: the app's terminals move to it, what
    /// it holds is given to the app as it stands ([`Session::replay`]), it
    /// leaves the background unless the app is there, and it is given the
    /// latest of each [`Route::ActiveKept`] input.
    fn promote(&mut self, key: LinkKey) {
        self.give_terminals(key);
        let tick = self.tick_for(key);
        let background = self.app_background;
        let kept: Vec<S::Input> = self.kept_active.iter().map(|(_, i)| i.clone()).collect();
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let mut outputs: Vec<Output<S::Event>> =
            slot.state.replay().into_iter().map(Output::Event).collect();
        outputs.extend(slot.state.tick(tick));
        outputs.extend(slot.state.background(background));
        for input in kept {
            outputs.extend(slot.state.input(input));
        }
        self.pending.push_back((key, outputs));
    }

    /// Puts the active remote's link in the background and `id`'s in
    /// front (plan 20261028_03, the 18:51 EDT amendment, item 3): `active`
    /// is written first; no link is closed or made.
    fn switch_remote(&mut self, id: RemoteId) {
        if self.remotes.active == Some(id) {
            log::info!("remotes: {id} is already in use");
            return;
        }
        if self.remotes.get(id).is_none() {
            log::info!("remotes: not switching to {id}: it is not paired");
            return;
        }
        if self.removing.contains(&id) {
            log::info!("remotes: not switching to {id}: it is being removed");
            return;
        }
        let old = self.active_key();
        let previous = self.remotes.active;
        self.remotes.active = Some(id);
        if !self.write_remotes() {
            self.remotes.active = previous;
            return;
        }
        log::info!("remotes: {id} in use; the one before in the background");
        if let Some(old) = old {
            let tick = self.tick_for(old);
            if let Some(slot) = self.slot_mut(old) {
                let mut outputs = slot.state.tick(tick);
                outputs.extend(slot.state.leave_foreground());
                outputs.extend(slot.state.background(true));
                self.pending.push_back((old, outputs));
            }
        }
        self.promote(LinkKey::Remote(id));
        self.flush();
    }

    /// Gives [`NetEvent::Remotes`] if the rows changed since last given.
    fn show_remotes(&mut self) {
        let links = &self.links;
        let mut rows = self.remotes.info_with(|id| {
            links
                .iter()
                .any(|l| l.key == LinkKey::Remote(id) && l.state.online())
        });
        // Each remote's last session, while its pane is listed, and its
        // collapsed drawer groups.
        for row in &mut rows {
            row.collapsed_workspaces = links
                .iter()
                .find(|l| l.key == LinkKey::Remote(row.id))
                .map(|l| l.collapsed.clone())
                .unwrap_or_default();
            row.last_session = links
                .iter()
                .find(|l| l.key == LinkKey::Remote(row.id))
                .and_then(|l| {
                    l.last_session
                        .clone()
                        .filter(|last| l.state.lists(&last.pane_id))
                });
        }
        if self.shown.as_ref() != Some(&rows) {
            self.shown = Some(rows.clone());
            self.emit(NetEvent::Remotes(rows));
        }
    }

    /// Writes the list; a failure is given as an error.
    fn write_remotes(&mut self) -> bool {
        match self.keys.set_remotes(&self.remotes) {
            Ok(()) => true,
            Err(e) => {
                log::error!("keys: writing the remotes: {e}");
                self.emit(NetEvent::Error(format!("writing the paired remotes: {e}")));
                false
            }
        }
    }

    /// An input from the app, where the session's [`Session::route`]
    /// says: `Net`'s own (pairing, remotes, the switch, the app's
    /// backgrounding), one for every link, one for a named remote's link,
    /// or the active link's.
    fn on_input(&mut self, input: S::Input) {
        match S::route(input) {
            Route::Net(input) => self.net_input(input),
            Route::Remote(remote, input) => {
                let key = LinkKey::Remote(remote);
                // Plugins act on the remote in use only (plan 20261028_04,
                // 3.10 item 3).
                match S::refuse_inactive(&input).filter(|_| !self.is_active(key)) {
                    Some(events) => events.into_iter().for_each(|e| self.emit(e)),
                    None => self.give(key, input),
                }
            }
            Route::AllKept(name, input) => {
                keep(&mut self.kept_all, name, input.clone());
                self.give_all(input);
            }
            Route::All(input) => self.give_all(input),
            Route::ActiveKept(name, input) => {
                keep(&mut self.kept_active, name, input.clone());
                if let Some(key) = self.active_key() {
                    self.give(key, input);
                }
            }
            Route::Active(input) => match self.active_key() {
                Some(key) => self.give(key, input),
                None => log::info!("no remote in use for {input:?}"),
            },
        }
    }

    fn keys_of_links(&self) -> Vec<LinkKey> {
        self.links.iter().map(|l| l.key).collect()
    }

    /// Gives `input` to `key`'s session, after the clock.
    fn give(&mut self, key: LinkKey, input: S::Input) {
        if self.index(key).is_none() {
            log::info!("no link for {input:?}");
            return;
        }
        self.give_with(key, |s| s.input(input));
    }

    /// Runs `f` on `key`'s session, after the clock, and keeps its view.
    fn give_with(&mut self, key: LinkKey, f: impl FnOnce(&mut S) -> Vec<Output<S::Event>>) {
        let tick = self.tick_for(key);
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let mut outputs = slot.state.tick(tick);
        outputs.extend(f(&mut slot.state));
        self.pending.push_back((key, outputs));
        self.keep_view(key);
    }

    fn give_all(&mut self, input: S::Input) {
        for key in self.keys_of_links() {
            self.give(key, input.clone());
        }
    }

    /// The inputs `Net` handles itself: pairing and removing remotes,
    /// the switch and the app's backgrounding. Removing the active remote
    /// goes over its link ([`Session::remove`]).
    fn net_input(&mut self, input: NetInput) {
        let remove = match input {
            NetInput::Pair(text) => {
                self.pair(&text);
                None
            }
            NetInput::CancelPairing => {
                self.cancel_pairing();
                None
            }
            NetInput::Unpair => match self.remotes.active {
                Some(id) => self.remove(id),
                None => {
                    self.emit(NetEvent::Unpaired { daemon: false });
                    None
                }
            },
            NetInput::RemoveRemote(id) => self.remove(id),
            NetInput::SetNickname { id, nickname } => {
                self.set_nickname(id, nickname.as_deref());
                None
            }
            NetInput::SetCollapsedWorkspaces { id, workspaces } => {
                self.set_collapsed(id, workspaces);
                None
            }
            NetInput::SwitchRemote(id) => {
                self.switch_remote(id);
                None
            }
            NetInput::Background(on) => {
                self.app_background = on;
                for key in self.keys_of_links() {
                    let background = on || !self.is_active(key);
                    if self.index(key).is_none() {
                        log::info!("no link for Background({background})");
                        continue;
                    }
                    self.give_with(key, |s| s.background(background));
                }
                None
            }
        };
        // The active remote's: `link.unpair` over its link.
        if let Some(id) = remove {
            match self.active_key() {
                Some(key) if self.index(key).is_some() => self.give_with(key, |s| s.remove(id)),
                Some(_) => log::info!("no link for RemoveRemote({id:?})"),
                None => log::info!("no remote in use for RemoveRemote({id:?})"),
            }
        }
    }

    /// Sets `id`'s nickname and writes the list; [`NetEvent::Remotes`] follows
    /// when what it shows changed (plan 20261024_02, the 2026-10-28 17:56
    /// EDT amendment).
    fn set_nickname(&mut self, id: RemoteId, nickname: Option<&str>) {
        if self.remotes.get(id).is_none() {
            self.emit(NetEvent::Error(format!("no remote {id} is paired")));
            return;
        }
        if !self.remotes.set_nickname(id, nickname) {
            return;
        }
        let kept = self.remotes.get(id).and_then(|r| r.nickname.clone());
        log::info!(
            "remotes: {id}'s nickname {}",
            if kept.is_some() { "set" } else { "cleared" }
        );
        if self.write_remotes() {
            self.show_remotes();
        }
    }

    /// Keeps `workspaces` as `id`'s collapsed drawer groups in its
    /// `state.redb`; [`NetEvent::Remotes`] follows when they changed.
    fn set_collapsed(&mut self, id: RemoteId, workspaces: Vec<String>) {
        let Some(slot) = self.slot_mut(LinkKey::Remote(id)) else {
            log::info!("no link for {id}'s collapsed workspaces");
            return;
        };
        if slot.collapsed == workspaces {
            return;
        }
        if let Some(r) = &slot.remote_state
            && let Err(e) = r.set_collapsed_workspaces(&workspaces)
        {
            log::warn!("state: keeping the collapsed workspaces: {e}");
        }
        slot.collapsed = workspaces;
        self.show_remotes();
    }

    /// Starts removing `id`: the active remote's `link.unpair` goes to its
    /// session (its id returned); any other gets a revoke probe.
    fn remove(&mut self, id: RemoteId) -> Option<RemoteId> {
        let Some(record) = self.remotes.get(id).cloned() else {
            self.emit(NetEvent::Error(format!("no remote {id} is paired")));
            return None;
        };
        if self.removing.contains(&id) {
            return None;
        }
        self.removing.push(id);
        if self.pairing(id) {
            self.end_probe("its remote is being removed");
        }
        self.end_check(id);
        if self.remotes.active == Some(id) {
            log::info!("remotes: removing {} (in use)", record.name);
            return Some(id);
        }
        log::info!(
            "remotes: removing {}; asking it to forget this phone",
            record.name
        );
        self.revoke(&record);
        None
    }

    /// Removes `id` here: its link and state closed and its directory
    /// deleted, its key deleted, the list written without it (last), then
    /// the events (decisions 22 and 23). Removing the active remote brings
    /// the most recently paired of the rest in front.
    fn finish_remove(&mut self, id: RemoteId, daemon: bool) {
        self.removing.retain(|r| *r != id);
        let Some(record) = self.remotes.get(id).cloned() else {
            return;
        };
        let was_active = self.remotes.active == Some(id);
        self.remotes.list.retain(|r| r.id != id);
        if was_active {
            self.remotes.active = self.remotes.most_recent(&self.removing);
        }
        // The link coming in front (the local socket's, with none left) is
        // made before the removed one goes, so the app's terminals move
        // to it.
        self.add_links();
        if was_active && let Some(key) = self.active_key() {
            self.promote(key);
        }
        self.drop_links();
        if let Some(dir) = self.config.data_dir.as_deref()
            && let Err(e) = RemoteStore::delete_dir(dir, id)
        {
            // Swept at the next start.
            log::warn!("state: deleting {}'s: {e}", record.name);
        }
        if let Err(e) = self.keys.delete_static_key(&record.key_name) {
            log::error!("keys: deleting {}'s key: {e}", record.name);
            self.emit(NetEvent::Error(format!(
                "deleting the key for {}: {e}",
                record.name
            )));
        }
        self.write_remotes();
        log::info!(
            "remotes: removed {}{}",
            record.name,
            if daemon { "" } else { " here only" }
        );
        self.emit(NetEvent::RemoteRemoved {
            id,
            name: record.name,
            daemon,
        });
        self.show_remotes();
        if self.remotes.list.is_empty() {
            self.emit(NetEvent::Unpaired { daemon });
        }
    }

    /// The clock now, as an input for `key`'s state. Given before every
    /// input and message, so the state's times are those of what it is
    /// told. The phone's local time of day goes with it, for reading clock
    /// times as relative when the daemon cannot say how to read a reply.
    fn tick_for(&mut self, key: LinkKey) -> Duration {
        if let Some(slot) = self.slot_mut(key) {
            slot.state.wall_clock();
        }
        self.now
    }

    /// Every link's state is told the time.
    fn tick_all(&mut self) {
        for key in self.keys_of_links() {
            let tick = self.tick_for(key);
            if let Some(slot) = self.slot_mut(key) {
                let outputs = slot.state.tick(tick);
                self.pending.push_back((key, outputs));
            }
        }
    }

    fn emit(&mut self, event: impl Into<S::Event>) {
        self.out.push(NetOut::Event(event.into()));
    }

    /// Gives `key`'s event to the app: as it is for the link in use,
    /// tagged with its remote otherwise ([`Session::in_background`]).
    fn route(&mut self, key: LinkKey, event: S::Event) {
        match key {
            LinkKey::Remote(remote) if !self.is_active(key) => {
                self.emit(S::in_background(remote, event))
            }
            _ => self.emit(event),
        }
    }

    /// Carries out the outputs waiting, in order, until none are left.
    fn flush(&mut self) {
        loop {
            while let Some((key, outputs)) = self.pending.pop_front() {
                self.carry_out(key, outputs);
                self.send_binary(key);
            }
            for key in self.keys_of_links() {
                self.write_next(key);
            }
            if self.pending.is_empty() {
                return;
            }
        }
    }

    /// Queues what `key`'s state has to send of kind 2: CHUNKs on the bulk
    /// queue, the rest on control. Dropped while the link is not open (the
    /// state ends its transfers when it hears so).
    fn send_binary(&mut self, key: LinkKey) {
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let messages = slot.state.take_binary();
        if messages.is_empty() {
            return;
        }
        let LinkConn::Open(open) = &mut slot.conn else {
            log::debug!(
                "not connected: {} binary message(s) dropped",
                messages.len()
            );
            return;
        };
        for (message, chunk_of) in messages {
            match chunk_of {
                Some(transfer) => open.bulk.push_back((message, transfer)),
                None => open.control.push_back(Control::Binary(message)),
            }
        }
    }

    /// Carries out `key`'s state's outputs: its events to the app, its
    /// requests on its link (logged and dropped while it is not open).
    fn carry_out(&mut self, key: LinkKey, outputs: Vec<Output<S::Event>>) {
        for output in outputs {
            let message: Vec<u8> = match output {
                Output::Event(e) => {
                    self.route(key, e);
                    continue;
                }
                Output::Send(request) => match serde_json::to_vec(&request) {
                    Ok(message) => message,
                    Err(e) => {
                        log::error!("serializing {}: {e}", request.method);
                        continue;
                    }
                },
                Output::Notify(note) => match serde_json::to_vec(&note) {
                    Ok(message) => message,
                    Err(e) => {
                        log::error!("serializing {}: {e}", note.method);
                        continue;
                    }
                },
                Output::Close(reason) => {
                    if self.slot_mut(key).is_some_and(|s| s.busy()) {
                        log::warn!("closing the connection: {reason}");
                        self.offline(key);
                    }
                    continue;
                }
                // The remote is removed: its link with it.
                Output::Remove { id, daemon } => {
                    self.finish_remove(id, daemon);
                    continue;
                }
                Output::Reconnect => {
                    self.reconnect_now(key);
                    continue;
                }
            };
            let Some(slot) = self.slot_mut(key) else {
                continue;
            };
            let LinkConn::Open(open) = &mut slot.conn else {
                log::debug!("not connected: a message to the daemon dropped");
                continue;
            };
            open.control.push_back(Control::Json(message));
        }
    }

    /// Keeps `key`'s agent list in its `state.redb` when the daemon gave a
    /// new one.
    fn keep_list(&mut self, key: LinkKey) {
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let Some(list) = slot.state.take_new_list() else {
            return;
        };
        if let Some(r) = &slot.remote_state
            && let Err(e) = r.set_agents(&list)
        {
            log::warn!("state: keeping the agent list: {e}");
        }
    }

    /// Stores a `session_id` that `hello` changed in `key`'s record.
    fn persist_session(&mut self, key: LinkKey) {
        let LinkKey::Remote(id) = key else {
            return;
        };
        let Some(current) = self
            .links
            .iter()
            .find(|l| l.key == key)
            .map(|l| l.state.session_id().map(str::to_string))
        else {
            return;
        };
        let Some(listed) = self.remotes.get_mut(id) else {
            return;
        };
        if listed.session_id == current {
            return;
        }
        listed.session_id = current;
        if let Err(e) = self.keys.set_remotes(&self.remotes) {
            log::warn!("storing the session id: {e}");
        }
    }

    /// Starts every link whose attempt is due; whether any was.
    fn start_due(&mut self) -> bool {
        let now = self.now;
        let due: Vec<LinkKey> = self
            .links
            .iter()
            .filter(|l| matches!(l.conn, LinkConn::Waiting(at) if at <= now))
            .map(|l| l.key)
            .collect();
        for key in &due {
            self.start_connect(*key);
        }
        !due.is_empty()
    }

    /// Starts connecting `key`'s link: over flankr link to the remote's
    /// addresses in order with its own phone key and `hello` in the
    /// handshake, or to the daemon's socket.
    fn start_connect(&mut self, key: LinkKey) {
        let record = match key {
            LinkKey::Remote(id) => match self.remotes.get(id) {
                Some(record) => Some(record.clone()),
                None => return,
            },
            LinkKey::Local => None,
        };
        let static_key: Option<Arc<dyn StaticKey>> = match &record {
            None => None,
            Some(server) => match self.keys.static_key(&server.key_name) {
                Ok(Some(k)) => Some(k),
                Ok(None) => {
                    self.route(
                        key,
                        NetEvent::Error(format!(
                            "paired with {}, but this client has no key; pair again",
                            server.name
                        ))
                        .into(),
                    );
                    self.offline(key);
                    return;
                }
                Err(e) => {
                    self.route(
                        key,
                        NetEvent::Error(format!("reading this client's key: {e}")).into(),
                    );
                    self.offline(key);
                    return;
                }
            },
        };
        let socket = self.config.socket.clone();
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        if let Some(server) = &record {
            slot.state.set_session_id(server.session_id.clone());
        }
        let mut hello = None;
        let mut events = Vec::new();
        for output in slot.state.connected() {
            match output {
                Output::Send(request) if hello.is_none() => {
                    hello = serde_json::to_vec(&request).ok();
                }
                Output::Event(e) => events.push(e),
                other => log::warn!("not sent before hello: {}", output_name(&other)),
            }
        }
        let started = match (hello, record, static_key) {
            (None, _, _) => {
                log::error!("the state gave no hello");
                false
            }
            (Some(hello), Some(server), Some(k)) => {
                match Connection::dial(
                    &FLANKR_PROFILE,
                    k,
                    &server.public_key,
                    &server.addresses,
                    Some(&hello),
                ) {
                    Ok(conn) => {
                        slot.conn = LinkConn::Linking {
                            conn: Box::new(conn),
                            address: String::new(),
                            deadline: Duration::MAX,
                        };
                        true
                    }
                    Err(e) => {
                        log::error!("connecting to {}: {e}", server.name);
                        false
                    }
                }
            }
            (Some(hello), _, _) => {
                slot.writes.clear();
                slot.conn = LinkConn::Dialing { hello };
                self.out.push(NetOut::Dial {
                    remote: key.remote(),
                    to: Dial::Unix(socket),
                });
                true
            }
        };
        if started {
            self.drive_link(key);
        }
        for e in events {
            self.route(key, e);
        }
        if !started {
            self.offline(key);
        }
    }

    /// `key`'s attempt failed or its connection ended: the next attempt
    /// is after its backoff (from the start again once it had said hello).
    fn offline(&mut self, key: LinkKey) {
        let now = self.now;
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        if slot.state.online() {
            slot.backoff.reset();
        }
        let delay = slot.backoff.next_delay();
        let was_busy = slot.busy();
        slot.conn = LinkConn::Waiting(now + delay);
        slot.writes.clear();
        let retry_in_ms = u32::try_from(delay.as_millis()).unwrap_or(u32::MAX);
        log::info!("net: the connection to {key:?} ended; retrying in {retry_in_ms} ms");
        let outputs = slot.state.disconnected(retry_in_ms);
        if was_busy {
            self.out.push(NetOut::Close {
                remote: key.remote(),
            });
        }
        self.pending.push_back((key, outputs));
    }

    /// How the last dial of `key` went.
    fn dialed(&mut self, key: LinkKey, result: Result<(), String>) {
        let (now, socket) = (self.now, self.config.socket.clone());
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        match (&mut slot.conn, result) {
            (LinkConn::Dialing { hello }, Ok(())) => {
                log::info!("connected to {}", socket.display());
                let mut open = Open::new(Wire::Socket { line: Vec::new() });
                open.control.push_back(Control::Json(std::mem::take(hello)));
                slot.conn = LinkConn::Open(Box::new(open));
            }
            (LinkConn::Dialing { .. }, Err(e)) => {
                log::debug!("connecting to {}: {e}", socket.display());
                self.offline(key);
            }
            (
                LinkConn::Linking {
                    conn,
                    address,
                    deadline,
                },
                result,
            ) => {
                match result {
                    Ok(()) => {
                        *deadline = now + HANDSHAKE_TIMEOUT;
                        conn.handle_dialed(address, Ok(()));
                    }
                    Err(e) => {
                        log::debug!("connecting to {address}: {e}");
                        conn.handle_dialed(address, Err(std::io::ErrorKind::Other));
                    }
                }
                self.drive_link(key);
            }
            _ => {}
        }
    }

    /// Bytes read from `key`'s connection.
    fn read(&mut self, key: LinkKey, bytes: &[u8]) {
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let conn = match &mut slot.conn {
            LinkConn::Linking { conn, .. } => conn,
            LinkConn::Open(open) => match &mut open.wire {
                Wire::Link(conn) => conn,
                Wire::Socket { line } => {
                    line.extend_from_slice(bytes);
                    let mut lines = Vec::new();
                    while let Some(end) = line.iter().position(|b| *b == b'\n') {
                        lines.push(line.drain(..=end).collect::<Vec<u8>>());
                    }
                    let too_long = line.len() > MAX_LINE;
                    for line in lines {
                        if line.len() > MAX_LINE {
                            log::warn!("a line from the daemon is over {MAX_LINE} bytes");
                            self.offline(key);
                            return;
                        }
                        self.count(line.len() as u64);
                        self.on_message(key, Message::Json(line));
                        // The message may have closed it.
                        if !self.slot_mut(key).is_some_and(|s| s.busy()) {
                            return;
                        }
                    }
                    if too_long {
                        log::warn!("a line from the daemon is over {MAX_LINE} bytes");
                        self.offline(key);
                    }
                    return;
                }
            },
            _ => return,
        };
        if conn.handle_input(bytes).is_ok() {
            self.drive_link(key);
        }
    }

    /// The last write on `key`'s connection was written.
    fn written(&mut self, key: LinkKey, transfer: Option<u32>) {
        let Some(i) = self.index(key) else {
            return;
        };
        let slot = &mut self.links[i];
        let Some(Some((counted, ours))) = slot.writes.pop_front() else {
            // The link's own, or none of this connection's.
            return;
        };
        if ours != transfer {
            log::debug!("written: {transfer:?}, but {ours:?} was being written");
        }
        self.bytes.fetch_add(counted, Ordering::Relaxed);
        if let Some(transfer) = ours {
            let outputs = slot.state.binary_written(transfer);
            self.pending.push_back((key, outputs));
        }
    }

    /// `key`'s connection reached its end.
    fn closed(&mut self, key: LinkKey) {
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        match &mut slot.conn {
            LinkConn::Waiting(_) => {}
            LinkConn::Dialing { .. } => self.offline(key),
            LinkConn::Linking { conn, .. } => {
                conn.handle_eof();
                self.drive_link(key);
            }
            LinkConn::Open(open) => match &mut open.wire {
                Wire::Socket { .. } => self.offline(key),
                Wire::Link(conn) => {
                    conn.handle_eof();
                    self.drive_link(key);
                }
            },
        }
    }

    /// Handshakes and dials that ran out of time move to the next address.
    fn timeouts(&mut self) {
        let now = self.now;
        let late: Vec<LinkKey> = self
            .links
            .iter()
            .filter(|l| matches!(&l.conn, LinkConn::Linking { deadline, .. } if *deadline <= now))
            .map(|l| l.key)
            .collect();
        for key in late {
            if let Some(LinkConn::Linking { conn, address, .. }) =
                self.slot_mut(key).map(|s| &mut s.conn)
            {
                log::debug!("reconnecting to {address}: timed out");
                conn.handle_dialed(address, Err(std::io::ErrorKind::TimedOut));
            }
            self.drive_link(key);
        }
    }

    /// Carries out what `key`'s link machine asks for.
    fn drive_link(&mut self, key: LinkKey) {
        loop {
            let now = self.now;
            let Some(slot) = self.slot_mut(key) else {
                return;
            };
            let conn = match &mut slot.conn {
                LinkConn::Linking { conn, .. } => conn,
                LinkConn::Open(open) => match &mut open.wire {
                    Wire::Link(conn) => conn,
                    Wire::Socket { .. } => return,
                },
                _ => return,
            };
            let Some(output) = conn.poll_output() else {
                return;
            };
            match output {
                LinkOutput::Transmit(bytes) => {
                    slot.writes.push_back(None);
                    self.out.push(NetOut::Write {
                        remote: key.remote(),
                        bytes,
                        transfer: None,
                    });
                }
                LinkOutput::Dial(to) => {
                    if let LinkConn::Linking {
                        address, deadline, ..
                    } = &mut slot.conn
                    {
                        address.clone_from(&to);
                        *deadline = now + CONNECT_TIMEOUT;
                    }
                    slot.writes.clear();
                    self.out.push(NetOut::Dial {
                        remote: key.remote(),
                        to: Dial::Tcp(to),
                    });
                }
                LinkOutput::Event(LinkEvent::Ready { .. }) => self.opened(key),
                LinkOutput::Event(LinkEvent::Message { protocol, bytes }) => {
                    self.count(bytes.len() as u64);
                    let message = match u8::try_from(protocol) {
                        Ok(KIND_JSON) => Message::Json(bytes),
                        Ok(KIND_TERMINAL) => Message::Terminal(bytes),
                        Ok(KIND_BINARY) => Message::Binary(bytes),
                        _ => {
                            log::debug!("ignoring a link message of kind {protocol}");
                            continue;
                        }
                    };
                    self.on_message(key, message);
                }
                LinkOutput::Event(LinkEvent::Closed(reason)) => {
                    match reason {
                        CloseReason::Unreachable { .. } => {
                            log::debug!("connecting to {key:?}: {reason}")
                        }
                        _ => log::debug!("the link to {key:?} closed: {reason}"),
                    }
                    self.offline(key);
                    return;
                }
                _ => {}
            }
        }
    }

    /// `key`'s handshake finished: the link is open.
    fn opened(&mut self, key: LinkKey) {
        let name = match key {
            LinkKey::Remote(id) => self.remotes.get(id).map(|r| r.name.clone()),
            LinkKey::Local => None,
        };
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let LinkConn::Linking { conn, address, .. } =
            std::mem::replace(&mut slot.conn, LinkConn::Waiting(Duration::ZERO))
        else {
            return;
        };
        log::info!("connected to {} at {address}", name.unwrap_or_default());
        slot.conn = LinkConn::Open(Box::new(Open::new(Wire::Link(conn))));
    }

    /// A message on `key`'s connection, to its session after the clock (a
    /// terminal frame after the time of day only).
    fn on_message(&mut self, key: LinkKey, message: Message) {
        let tick = self.tick_for(key);
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        let outputs = match message {
            Message::Terminal(frame) => slot.state.terminal_frame(&frame),
            Message::Binary(message) => {
                let mut outputs = slot.state.tick(tick);
                outputs.extend(slot.state.binary(&message));
                outputs
            }
            Message::Json(message) => match serde_json::from_slice::<Incoming>(&message) {
                Ok(message) => {
                    let mut outputs = slot.state.tick(tick);
                    outputs.extend(slot.state.incoming(message));
                    outputs
                }
                Err(e) => {
                    log::warn!("a message from the daemon is not JSON-RPC: {e}");
                    return;
                }
            },
            other => {
                log::debug!("ignoring a link message of kind {:?}", other.kind());
                return;
            }
        };
        self.pending.push_back((key, outputs));
        self.persist_session(key);
        self.keep_list(key);
    }

    /// Gives `key`'s next write, if none is being written: from control
    /// while it has any, else one CHUNK.
    fn write_next(&mut self, key: LinkKey) {
        let Some(i) = self.index(key) else {
            return;
        };
        loop {
            let slot = &mut self.links[i];
            let LinkConn::Open(open) = &mut slot.conn else {
                return;
            };
            if slot.writes.iter().any(Option::is_some) {
                return;
            }
            let (message, transfer) = if let Some(c) = open.control.pop_front() {
                (c, None)
            } else if let Some((m, t)) = open.bulk.pop_front() {
                (Control::Binary(m), Some(t))
            } else {
                return;
            };
            let (bytes, counted) = match (&mut open.wire, message) {
                (Wire::Socket { .. }, Control::Json(mut line)) => {
                    line.push(b'\n');
                    let n = line.len() as u64;
                    (line, n)
                }
                // The socket carries no kind 2 (decision 3.2): dropped, a
                // CHUNK as written.
                (Wire::Socket { .. }, Control::Binary(_)) => {
                    log::warn!("a binary message for the local socket dropped");
                    if let Some(transfer) = transfer {
                        let outputs = slot.state.binary_written(transfer);
                        self.pending.push_back((key, outputs));
                    }
                    continue;
                }
                (Wire::Link(conn), message) => {
                    let (kind, message) = match message {
                        Control::Json(m) => (KIND_JSON, m),
                        Control::Binary(m) => (KIND_BINARY, m),
                    };
                    if let Err(e) = conn.send(kind.into(), &message) {
                        log::debug!("writing to the daemon: {e}");
                        self.offline(key);
                        return;
                    }
                    let mut bytes = Vec::new();
                    while let Some(output) = conn.poll_output() {
                        match output {
                            LinkOutput::Transmit(b) => bytes.extend_from_slice(&b),
                            other => log::debug!("after a send: {other:?}"),
                        }
                    }
                    (bytes, message.len() as u64)
                }
            };
            slot.writes.push_back(Some((counted, transfer)));
            self.out.push(NetOut::Write {
                remote: key.remote(),
                bytes,
                transfer,
            });
            return;
        }
    }
}

/// What an output is, for the log.
fn output_name<E>(output: &Output<E>) -> String {
    match output {
        Output::Event(_) => "an event".to_string(),
        Output::Send(r) => r.method.clone(),
        Output::Notify(n) => n.method.clone(),
        Output::Close(why) => format!("close ({why})"),
        Output::Remove { .. } => "remove".to_string(),
        Output::Reconnect => "reconnect".to_string(),
    }
}

/// Keeps `input` as the latest of `name` in `kept`.
fn keep<I>(kept: &mut Vec<(&'static str, I)>, name: &'static str, input: I) {
    match kept.iter_mut().find(|(n, _)| *n == name) {
        Some(slot) => slot.1 = input,
        None => kept.push((name, input)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use libflankr_proto::link::{
        self as link, MODE_RECONNECT, PairAck, PairRefusal, PairResult, StaticKeypair,
        generate_keypair,
    };
    use libflankr_proto::{Id, Request, Response};
    use libhardline::{PairEvent, PairOutput, PairSession};
    use serde_json::json;

    use super::*;
    use crate::keys::ServerRecord;

    /// What the test sessions were told, in order, as `"<n> <what>"`.
    #[derive(Default)]
    pub(crate) struct Log {
        next: usize,
        pub(crate) lines: Vec<String>,
    }

    pub(crate) type Shared = Arc<Mutex<Log>>;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum In {
        Net(NetInput),
        To(RemoteId, Box<In>),
        Setting(u8),
        Drawer(bool),
        Mic(bool),
        Say(&'static str),
        Plugin,
        /// Sends a request with this method.
        Send(&'static str),
        /// Queues `control` kind-2 messages and `chunks` CHUNKs of
        /// transfer 7.
        Blob {
            control: u8,
            chunks: u8,
        },
        /// The session closes the connection (a ping gone unanswered).
        Close,
        /// The session asks to connect now (a refresh).
        Reconnect,
        /// Queues this many CHUNKs of 512 KiB, of transfer 9 (drive's
        /// tests).
        #[cfg_attr(not(any(feature = "tokio", feature = "async-io")), allow(dead_code))]
        Big(u8),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum Ev {
        Net(NetEvent),
        Background(RemoteId, Box<Ev>),
        /// Session `n` saw this.
        Saw(usize, String),
        Refused,
    }

    impl From<NetEvent> for Ev {
        fn from(e: NetEvent) -> Ev {
            Ev::Net(e)
        }
    }

    /// A session that logs what it is told and gives each input back.
    pub(crate) struct Test {
        n: usize,
        log: Shared,
        terminals: Arc<Terminals>,
        session_id: Option<String>,
        online: bool,
        binary: Vec<(Vec<u8>, Option<u32>)>,
    }

    impl Test {
        fn note(&self, what: impl Into<String>) {
            let what = what.into();
            self.log
                .lock()
                .unwrap()
                .lines
                .push(format!("{} {what}", self.n));
        }
    }

    impl Session for Test {
        type Input = In;
        type Event = Ev;
        type Config = Shared;

        fn new(_: &str, log: &Shared, terminals: Arc<Terminals>, _: PathBuf) -> Test {
            let n = {
                let mut log = log.lock().unwrap();
                log.next += 1;
                log.next
            };
            let t = Test {
                n,
                log: Arc::clone(log),
                terminals,
                session_id: None,
                online: false,
                binary: Vec::new(),
            };
            t.note("new");
            t
        }

        fn route(input: In) -> Route<In> {
            match input {
                In::Net(input) => Route::Net(input),
                In::To(remote, input) => Route::Remote(remote, *input),
                In::Setting(_) => Route::AllKept("setting", input),
                In::Drawer(_) => Route::ActiveKept("drawer", input),
                In::Mic(_) => Route::All(input),
                _ => Route::Active(input),
            }
        }

        fn refuse_inactive(input: &In) -> Option<Vec<Ev>> {
            (*input == In::Plugin).then(|| vec![Ev::Refused])
        }

        fn in_background(remote: RemoteId, event: Ev) -> Ev {
            Ev::Background(remote, Box::new(event))
        }

        fn input(&mut self, input: In) -> Vec<Output<Ev>> {
            let what = format!("{input:?}");
            self.note(what.clone());
            let mut out = vec![Output::Event(Ev::Saw(self.n, what))];
            match input {
                In::Send(method) => {
                    out.push(Output::Send(Request::new(Id::Number(9), method, json!({}))))
                }
                In::Blob { control, chunks } => {
                    for i in 0..control {
                        self.binary.push((format!("c{i}").into_bytes(), None));
                    }
                    for i in 0..chunks {
                        self.binary.push((format!("k{i}").into_bytes(), Some(7)));
                    }
                }
                In::Close => out.push(Output::Close("no answer to a ping".into())),
                In::Reconnect => out.push(Output::Reconnect),
                In::Big(chunks) => {
                    for _ in 0..chunks {
                        self.binary.push((vec![0; 512 * 1024], Some(9)));
                    }
                }
                _ => {}
            }
            out
        }

        fn tick(&mut self, now: Duration) -> Vec<Output<Ev>> {
            self.note(format!("tick {}", now.as_millis()));
            Vec::new()
        }

        fn background(&mut self, on: bool) -> Vec<Output<Ev>> {
            self.note(format!("background {on}"));
            Vec::new()
        }

        fn remove(&mut self, id: RemoteId) -> Vec<Output<Ev>> {
            self.note("remove");
            // As if its daemon answered `link.unpair`.
            vec![Output::Remove { id, daemon: true }]
        }

        fn connected(&mut self) -> Vec<Output<Ev>> {
            self.note("connected");
            let hello = Request::new(
                Id::Number(1),
                "hello",
                json!({"session_id": self.session_id}),
            );
            vec![Output::Send(hello)]
        }

        fn disconnected(&mut self, retry_in_ms: u32) -> Vec<Output<Ev>> {
            self.online = false;
            self.note(format!("disconnected {retry_in_ms}"));
            Vec::new()
        }

        fn incoming(&mut self, message: Incoming) -> Vec<Output<Ev>> {
            self.online = true;
            if let Incoming::Response(r) = &message
                && let Some(id) = r.result.as_ref().and_then(|v| v["session_id"].as_str())
            {
                self.session_id = Some(id.to_string());
            }
            self.note("incoming");
            vec![Output::Event(Ev::Saw(self.n, "incoming".into()))]
        }

        fn terminal_frame(&mut self, frame: &[u8]) -> Vec<Output<Ev>> {
            self.note(format!("frame {}", frame.len()));
            Vec::new()
        }

        fn binary(&mut self, bytes: &[u8]) -> Vec<Output<Ev>> {
            self.note(format!("binary {}", bytes.len()));
            Vec::new()
        }

        fn binary_written(&mut self, transfer: u32) -> Vec<Output<Ev>> {
            self.note(format!("written {transfer}"));
            Vec::new()
        }

        fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)> {
            std::mem::take(&mut self.binary)
        }

        fn terminals(&self) -> &Arc<Terminals> {
            &self.terminals
        }

        fn trade_terminals(&mut self, other: &mut Test) {
            self.terminals.swap_with(&other.terminals);
            std::mem::swap(&mut self.terminals, &mut other.terminals);
        }

        fn online(&self) -> bool {
            self.online
        }

        fn session_id(&self) -> Option<&str> {
            self.session_id.as_deref()
        }

        fn set_session_id(&mut self, session_id: Option<String>) {
            self.session_id = session_id;
        }

        fn replay(&self) -> Vec<Ev> {
            self.note("replay");
            vec![Ev::Saw(self.n, "replay".into())]
        }

        fn leave_foreground(&mut self) -> Vec<Output<Ev>> {
            self.note("leave");
            Vec::new()
        }
    }

    /// Keys in memory: the remotes list, and the static keys given.
    #[derive(Default)]
    struct Keys {
        remotes: Arc<Mutex<Remotes>>,
        keys: Held,
    }

    /// The phone's keys, by name.
    pub(crate) type Held = Arc<Mutex<HashMap<String, Arc<dyn StaticKey>>>>;

    impl KeyStore for Keys {
        fn remotes(&mut self) -> Result<Remotes, String> {
            Ok(self.remotes.lock().unwrap().clone())
        }

        fn set_remotes(&mut self, remotes: &Remotes) -> Result<(), String> {
            *self.remotes.lock().unwrap() = remotes.clone();
            Ok(())
        }

        fn static_key(&mut self, name: &str) -> Result<Option<Arc<dyn StaticKey>>, String> {
            Ok(self.keys.lock().unwrap().get(name).cloned())
        }

        fn generate_static_key(&mut self, name: &str) -> Result<Arc<dyn StaticKey>, String> {
            let key: Arc<dyn StaticKey> = Arc::new(generate_keypair().unwrap());
            self.keys
                .lock()
                .unwrap()
                .insert(name.to_string(), Arc::clone(&key));
            Ok(key)
        }

        fn delete_static_key(&mut self, name: &str) -> Result<(), String> {
            self.keys.lock().unwrap().remove(name);
            Ok(())
        }
    }

    fn record(n: u8) -> ServerRecord {
        ServerRecord::new(format!("m{n}"), [n; 32], vec!["127.0.0.1:7347".into()])
    }

    struct Rig {
        net: Net<Test>,
        log: Shared,
        stored: Arc<Mutex<Remotes>>,
        a: RemoteId,
        b: RemoteId,
        held: Held,
        /// The routing tests' rigs: their connections are left out of the
        /// log and events.
        quiet: bool,
    }

    /// `Net` with `count` remotes paired (0 to 2), the first active, and
    /// no keys for them.
    fn rig(count: usize) -> (Rig, Vec<Ev>) {
        let list = [record(1), record(2)].into_iter().take(count).collect();
        let (mut rig, out) = setup(list, HashMap::new());
        rig.quiet = true;
        let events = rig.quiet_events(out);
        (rig, events)
    }

    /// `Net` with `list` paired, the first active, and `keys`; what it
    /// gave at the start.
    fn setup(
        list: Vec<ServerRecord>,
        keys: HashMap<String, Arc<dyn StaticKey>>,
    ) -> (Rig, Vec<NetOut<Test>>) {
        let (a, b) = (
            list.first().map_or(record(1).id, |r| r.id),
            list.get(1).map_or(record(2).id, |r| r.id),
        );
        let (mut net, log, stored, held) = machine(list, keys);
        let out = net.start(Duration::ZERO, 1_000);
        let rig = Rig {
            net,
            log,
            stored,
            a,
            b,
            held,
            quiet: false,
        };
        (rig, out)
    }

    /// `Net` with `list` paired, the first active, and `keys`, not yet
    /// started; its sessions' log, its stored list and its keys.
    pub(crate) fn machine(
        list: Vec<ServerRecord>,
        keys: HashMap<String, Arc<dyn StaticKey>>,
    ) -> (Net<Test>, Shared, Arc<Mutex<Remotes>>, Held) {
        let mut remotes = Remotes::default();
        remotes.list = list;
        remotes.active = remotes.list.first().map(|r| r.id);
        let stored = Arc::new(Mutex::new(remotes));
        let held: Held = Arc::new(Mutex::new(keys));
        let keys = Keys {
            remotes: Arc::clone(&stored),
            keys: Arc::clone(&held),
        };
        let log = Shared::default();
        let config = NetConfig {
            client: "test".into(),
            device_name: "test".into(),
            socket: "/nonexistent".into(),
            backoff_initial: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            data_dir: None,
            pairing_window: Duration::from_secs(600),
            cache_dir: None,
            loopback_pairing: true,
        };
        let net = Net::new(config, Arc::clone(&log), Box::new(keys));
        (net, log, stored, held)
    }

    impl Rig {
        fn send(&mut self, input: In) -> Vec<Ev> {
            let out = self.net.handle(NetIn::Input(input));
            self.quiet_events(out)
        }

        /// `out`'s events, but a quiet rig's "no key" errors.
        fn quiet_events(&self, out: Vec<NetOut<Test>>) -> Vec<Ev> {
            events(out)
                .into_iter()
                .filter(|e| {
                    !self.quiet
                        || !matches!(e, Ev::Net(NetEvent::Error(m)) if m.contains("has no key"))
                })
                .collect()
        }

        fn input(&mut self, input: In) -> Vec<NetOut<Test>> {
            self.net.handle(NetIn::Input(input))
        }

        fn tick(&mut self, ms: u64) -> Vec<NetOut<Test>> {
            self.net.handle(NetIn::Tick {
                now: Duration::from_millis(ms),
                unix: 1_000,
            })
        }

        /// The log since last taken, without the ticks.
        fn log(&self) -> Vec<String> {
            std::mem::take(&mut self.log.lock().unwrap().lines)
                .into_iter()
                .filter(|l| !l.contains(" tick "))
                .filter(|l| {
                    !self.quiet || !(l.ends_with(" connected") || l.contains(" disconnected "))
                })
                .collect()
        }
    }

    fn events(out: Vec<NetOut<Test>>) -> Vec<Ev> {
        out.into_iter()
            .filter_map(|o| match o {
                NetOut::Event(e) => Some(e),
                _ => None,
            })
            .collect()
    }

    fn remotes_shown(events: &[Ev]) -> Option<&Vec<RemoteInfo>> {
        events.iter().rev().find_map(|e| match e {
            Ev::Net(NetEvent::Remotes(rows)) => Some(rows),
            _ => None,
        })
    }

    #[test]
    fn with_none_paired_the_local_socket_takes_the_inputs() {
        let (mut rig, events) = rig(0);
        assert_eq!(remotes_shown(&events), Some(&Vec::new()));
        assert_eq!(rig.log(), ["1 new", "1 background false"]);
        assert_eq!(rig.send(In::Say("hi")), [Ev::Saw(1, "Say(\"hi\")".into())]);
        assert_eq!(rig.log(), ["1 Say(\"hi\")"]);
        // The app's terminals are the local session's.
        assert!(Arc::ptr_eq(
            rig.net.links[0].state.terminals(),
            rig.net.terminals()
        ));
        // Nothing to unpair.
        assert_eq!(
            rig.send(In::Net(NetInput::Unpair)),
            [Ev::Net(NetEvent::Unpaired { daemon: false })]
        );
    }

    #[test]
    fn each_route_reaches_its_links() {
        let (mut rig, events) = rig(2);
        let rows = remotes_shown(&events).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].active && !rows[1].active);
        // The second is in the background from the start.
        assert_eq!(
            rig.log(),
            ["1 new", "1 background false", "2 new", "2 background true"]
        );
        let (a, b) = (rig.a, rig.b);
        // Active: the one in use, its events as they are.
        assert_eq!(rig.send(In::Say("x")), [Ev::Saw(1, "Say(\"x\")".into())]);
        // One remote's: the other's events tagged with it.
        assert_eq!(
            rig.send(In::To(b, Box::new(In::Say("y")))),
            [Ev::Background(b, Box::new(Ev::Saw(2, "Say(\"y\")".into())))]
        );
        // A plugin input for a remote not in use is refused; in use, given.
        assert_eq!(rig.send(In::To(b, Box::new(In::Plugin))), [Ev::Refused]);
        assert_eq!(
            rig.send(In::To(a, Box::new(In::Plugin))),
            [Ev::Saw(1, "Plugin".into())]
        );
        // All: every link.
        assert_eq!(
            rig.send(In::Mic(true)),
            [
                Ev::Saw(1, "Mic(true)".into()),
                Ev::Background(b, Box::new(Ev::Saw(2, "Mic(true)".into())))
            ]
        );
        assert_eq!(
            rig.log(),
            [
                "1 Say(\"x\")",
                "2 Say(\"y\")",
                "1 Plugin",
                "1 Mic(true)",
                "2 Mic(true)"
            ]
        );
    }

    #[test]
    fn the_app_in_the_background_puts_every_link_there() {
        let (mut rig, _) = rig(2);
        rig.log();
        assert!(rig.send(In::Net(NetInput::Background(true))).is_empty());
        assert_eq!(rig.log(), ["1 background true", "2 background true"]);
        rig.send(In::Net(NetInput::Background(false)));
        assert_eq!(rig.log(), ["1 background false", "2 background true"]);
    }

    #[test]
    fn switching_brings_a_link_in_front_with_the_kept_inputs() {
        let (mut rig, _) = rig(2);
        let (a, b) = (rig.a, rig.b);
        rig.send(In::Setting(1));
        rig.send(In::Drawer(true));
        rig.send(In::Setting(2));
        rig.log();
        let events = rig.send(In::Net(NetInput::SwitchRemote(b)));
        // The one before leaves; the new one replays what it holds, wakes
        // and is given the drawer, its events now as they are.
        assert_eq!(
            rig.log(),
            [
                "1 leave",
                "1 background true",
                "2 replay",
                "2 background false",
                "2 Drawer(true)"
            ]
        );
        assert_eq!(events[0], Ev::Saw(2, "replay".into()));
        assert_eq!(events[1], Ev::Saw(2, "Drawer(true)".into()));
        let rows = remotes_shown(&events).unwrap();
        assert!(!rows[0].active && rows[1].active);
        assert_eq!(rig.stored.lock().unwrap().active, Some(b));
        // The app's terminals moved with it.
        assert!(Arc::ptr_eq(
            rig.net.links[1].state.terminals(),
            rig.net.terminals()
        ));
        // Already in use: nothing.
        assert!(rig.send(In::Net(NetInput::SwitchRemote(b))).is_empty());
        assert!(rig.log().is_empty());
        // Removing both leaves the local socket's link, made with the
        // latest setting only.
        rig.send(In::Net(NetInput::RemoveRemote(a)));
        let events = rig.send(In::Net(NetInput::RemoveRemote(b)));
        assert!(events.contains(&Ev::Net(NetEvent::Unpaired { daemon: true })));
        let log = rig.log();
        let made = log.iter().position(|l| l == "3 new").unwrap();
        assert_eq!(log[made + 1], "3 Setting(2)");
        assert_eq!(log[made + 2], "3 background false");
    }

    #[test]
    fn removing_the_remote_in_use_goes_over_its_link_and_brings_the_next_in() {
        let (mut rig, _) = rig(2);
        let (a, b) = (rig.a, rig.b);
        rig.log();
        let events = rig.send(In::Net(NetInput::Unpair));
        assert_eq!(rig.log(), ["1 remove", "2 replay", "2 background false"]);
        assert_eq!(
            events[0],
            Ev::Net(NetEvent::RemoteRemoved {
                id: a,
                name: "m1".into(),
                daemon: true
            })
        );
        let rows = remotes_shown(&events).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].id == b && rows[0].active);
        assert_eq!(rig.stored.lock().unwrap().list.len(), 1);
        assert_eq!(rig.net.links.len(), 1);
        // One not in use is removed after what asked, here only.
        let (mut rig, _) = self::rig(2);
        let events = rig.send(In::Net(NetInput::RemoveRemote(b)));
        assert_eq!(
            events,
            [
                Ev::Net(NetEvent::RemoteRemoved {
                    id: b,
                    name: "m2".into(),
                    daemon: false
                }),
                Ev::Net(NetEvent::Remotes(rows_of(&rig.net)))
            ]
        );
        let none = record(9).id;
        assert_eq!(
            rig.send(In::Net(NetInput::RemoveRemote(none))),
            [Ev::Net(NetEvent::Error(format!(
                "no remote {none} is paired"
            )))]
        );
    }

    fn rows_of(net: &Net<Test>) -> Vec<RemoteInfo> {
        net.shown.clone().unwrap()
    }

    #[test]
    fn nicknames_and_collapsed_groups_show_in_the_rows() {
        let (mut rig, _) = rig(2);
        let b = rig.b;
        let events = rig.send(In::Net(NetInput::SetNickname {
            id: b,
            nickname: Some("desk".into()),
        }));
        let rows = remotes_shown(&events).unwrap();
        assert_eq!(rows[1].nickname.as_deref(), Some("desk"));
        assert_eq!(
            rig.stored.lock().unwrap().list[1].nickname.as_deref(),
            Some("desk")
        );
        // The same again shows nothing new.
        assert!(
            rig.send(In::Net(NetInput::SetNickname {
                id: b,
                nickname: Some("desk".into()),
            }))
            .is_empty()
        );
        let events = rig.send(In::Net(NetInput::SetCollapsedWorkspaces {
            id: b,
            workspaces: vec!["w1".into()],
        }));
        assert_eq!(
            remotes_shown(&events).unwrap()[1].collapsed_workspaces,
            ["w1"]
        );
    }

    #[test]
    fn the_sessions_are_told_the_time_every_tick() {
        let (mut rig, _) = rig(1);
        let ticks = |rig: &Rig| {
            rig.log
                .lock()
                .unwrap()
                .lines
                .iter()
                .filter(|l| l.contains(" tick "))
                .count()
        };
        let out = rig.tick(0);
        assert!(matches!(out.last(), Some(NetOut::WakeAt(t)) if *t == TICK));
        assert_eq!(ticks(&rig), 1);
        rig.tick(100);
        assert_eq!(ticks(&rig), 1);
        let out = rig.tick(260);
        assert_eq!(ticks(&rig), 2);
        assert!(matches!(out.last(), Some(NetOut::WakeAt(t)) if *t == Duration::from_millis(510)));
        // An input is given after the clock, at the latest Tick's time.
        rig.send(In::Say("x"));
        let lines = rig.log.lock().unwrap().lines.clone();
        assert_eq!(&lines[lines.len() - 2..], ["1 tick 260", "1 Say(\"x\")"]);
    }

    // --- The connections (round 2) -----------------------------------------

    fn dials(out: &[NetOut<Test>]) -> Vec<(RemoteKey, Dial)> {
        out.iter()
            .filter_map(|o| match o {
                NetOut::Dial { remote, to } => Some((*remote, to.clone())),
                _ => None,
            })
            .collect()
    }

    fn writes(out: &[NetOut<Test>]) -> Vec<(Vec<u8>, Option<u32>)> {
        out.iter()
            .filter_map(|o| match o {
                NetOut::Write {
                    bytes, transfer, ..
                } => Some((bytes.clone(), *transfer)),
                _ => None,
            })
            .collect()
    }

    /// The one write in `out`, of no transfer.
    fn one(out: &[NetOut<Test>]) -> Vec<u8> {
        let mut w = writes(out);
        assert_eq!(w.len(), 1, "one write");
        let (bytes, transfer) = w.remove(0);
        assert_eq!(transfer, None);
        bytes
    }

    fn closes(out: &[NetOut<Test>]) -> usize {
        out.iter()
            .filter(|o| matches!(o, NetOut::Close { .. }))
            .count()
    }

    fn wake(out: &[NetOut<Test>]) -> Duration {
        match out.last() {
            Some(NetOut::WakeAt(at)) => *at,
            _ => panic!("no WakeAt last"),
        }
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    impl Rig {
        fn at(&mut self, now: Duration) -> Vec<NetOut<Test>> {
            self.net.handle(NetIn::Tick { now, unix: 1_000 })
        }

        fn give(&mut self, input: NetIn<Test>) -> Vec<NetOut<Test>> {
            self.net.handle(input)
        }
    }

    const NOTE: &[u8] = b"{\"jsonrpc\":\"2.0\",\"method\":\"x\",\"params\":{}}\n";

    #[test]
    fn the_local_socket_says_hello_first_and_reads_lines() {
        let (mut rig, out) = setup(Vec::new(), HashMap::new());
        let local = RemoteKey::Local;
        assert_eq!(dials(&out), [(local, Dial::Unix("/nonexistent".into()))]);
        assert_eq!(rig.log(), ["1 new", "1 background false", "1 connected"]);
        // Open: `hello` is the first line.
        let out = rig.give(NetIn::Dialed { remote: local });
        let hello = one(&out);
        assert!(hello.ends_with(b"\n"));
        let request: Request = serde_json::from_slice(&hello).unwrap();
        assert_eq!(request.method, "hello");
        assert_eq!(rig.net.link_bytes(), 0);
        assert!(
            writes(&rig.give(NetIn::Written {
                remote: local,
                transfer: None
            }))
            .is_empty()
        );
        assert_eq!(rig.net.link_bytes(), hello.len() as u64);
        // Lines, whole or in parts.
        let (first, rest) = NOTE.split_at(10);
        let mut bytes = NOTE.to_vec();
        bytes.extend_from_slice(first);
        let events = events(rig.give(NetIn::Bytes {
            remote: local,
            bytes,
        }));
        assert_eq!(events, [Ev::Saw(1, "incoming".into())]);
        rig.give(NetIn::Bytes {
            remote: local,
            bytes: rest.to_vec(),
        });
        assert_eq!(rig.log(), ["1 incoming", "1 incoming"]);
        assert_eq!(rig.net.link_bytes(), (hello.len() + 2 * NOTE.len()) as u64);
        // One write at a time, in order.
        let out = rig.input(In::Send("a"));
        assert_eq!(writes(&out).len(), 1);
        assert!(writes(&rig.input(In::Send("b"))).is_empty());
        let out = rig.give(NetIn::Written {
            remote: local,
            transfer: None,
        });
        let b = one(&out);
        let b: Request = serde_json::from_slice(&b).unwrap();
        assert_eq!(b.method, "b");
        rig.log();
        // Its end: after the backoff, from the start since it was online.
        let out = rig.give(NetIn::Closed { remote: local });
        assert_eq!(rig.log(), ["1 disconnected 1000"]);
        assert_eq!(closes(&out), 1);
        assert!(dials(&rig.at(Duration::from_millis(999))).is_empty());
        let out = rig.at(secs(1));
        assert_eq!(dials(&out).len(), 1);
        // Not reached: doubled.
        let out = rig.give(NetIn::DialFailed {
            remote: local,
            error: "refused".into(),
        });
        assert_eq!(closes(&out), 1);
        assert!(rig.log().contains(&"1 disconnected 2000".to_string()));
        assert!(dials(&rig.at(Duration::from_millis(2_999))).is_empty());
        assert_eq!(dials(&rig.at(secs(3))).len(), 1);
    }

    #[test]
    fn a_line_over_the_limit_closes_the_socket() {
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        let local = RemoteKey::Local;
        rig.give(NetIn::Dialed { remote: local });
        rig.log();
        let out = rig.give(NetIn::Bytes {
            remote: local,
            bytes: vec![b'x'; MAX_LINE + 1],
        });
        assert_eq!(closes(&out), 1);
        assert_eq!(rig.log(), ["1 disconnected 1000"]);
    }

    /// The daemon's side of a link, for the tests.
    struct Daemon {
        conn: Connection,
    }

    impl Daemon {
        /// Reads the phone's first handshake message (after the mode byte),
        /// authorizes it, and gives its reply and the `hello` it carried.
        fn accept(key: StaticKeypair, handshake: &[u8]) -> (Daemon, Vec<u8>, Vec<u8>) {
            assert_eq!(handshake[0], MODE_RECONNECT);
            let mut conn = Connection::server(&FLANKR_PROFILE, key).unwrap();
            conn.handle_input(&handshake[1..]).unwrap();
            let mut daemon = Daemon { conn };
            assert!(matches!(
                daemon.outputs()[..],
                [LinkOutput::Event(LinkEvent::Authorize { .. })]
            ));
            daemon.conn.authorize(true).unwrap();
            let mut reply = Vec::new();
            let mut hello = Vec::new();
            for o in daemon.outputs() {
                match o {
                    LinkOutput::Transmit(b) => reply.extend(b),
                    LinkOutput::Event(LinkEvent::Ready { first, .. }) => hello = first,
                    _ => {}
                }
            }
            (daemon, reply, hello)
        }

        fn outputs(&mut self) -> Vec<LinkOutput> {
            std::iter::from_fn(|| self.conn.poll_output()).collect()
        }

        fn send(&mut self, kind: u8, message: &[u8]) -> Vec<u8> {
            self.conn.send(kind.into(), message).unwrap();
            let mut bytes = Vec::new();
            for o in self.outputs() {
                if let LinkOutput::Transmit(b) = o {
                    bytes.extend(b);
                }
            }
            bytes
        }

        /// The messages in what the phone wrote, as `(kind, bytes)`.
        fn read(&mut self, bytes: &[u8]) -> Vec<(u16, Vec<u8>)> {
            self.conn.handle_input(bytes).unwrap();
            self.outputs()
                .into_iter()
                .filter_map(|o| match o {
                    LinkOutput::Event(LinkEvent::Message { protocol, bytes }) => {
                        Some((protocol, bytes))
                    }
                    _ => None,
                })
                .collect()
        }
    }

    /// One remote over the link, at two addresses, with this phone's key.
    fn link_rig() -> (Rig, Vec<NetOut<Test>>, StaticKeypair, RemoteKey) {
        let server = generate_keypair().unwrap();
        let phone = generate_keypair().unwrap();
        let mut record = ServerRecord::new(
            "m1".to_string(),
            server.public,
            vec!["10.0.0.1:7347".into(), "10.0.0.2:7347".into()],
        );
        record.session_id = Some("companion:s1".into());
        let mut keys: HashMap<String, Arc<dyn StaticKey>> = HashMap::new();
        keys.insert(record.key_name.clone(), Arc::new(phone));
        let (rig, out) = setup(vec![record], keys);
        let remote = RemoteKey::Remote(rig.a);
        (rig, out, server, remote)
    }

    /// The link of [`link_rig`], open on its first address.
    fn open_link() -> (Rig, Daemon, RemoteKey) {
        let (mut rig, _, server, remote) = link_rig();
        let out = rig.give(NetIn::Dialed { remote });
        let handshake = one(&out);
        let (daemon, reply, _) = Daemon::accept(server, &handshake);
        rig.give(NetIn::Written {
            remote,
            transfer: None,
        });
        rig.give(NetIn::Bytes {
            remote,
            bytes: reply,
        });
        rig.log();
        (rig, daemon, remote)
    }

    #[test]
    fn the_link_tries_each_address_and_carries_hello_in_its_handshake() {
        let (mut rig, out, server, remote) = link_rig();
        assert_eq!(dials(&out), [(remote, Dial::Tcp("10.0.0.1:7347".into()))]);
        // The first is not reached: the second.
        let out = rig.give(NetIn::DialFailed {
            remote,
            error: "refused".into(),
        });
        assert_eq!(dials(&out), [(remote, Dial::Tcp("10.0.0.2:7347".into()))]);
        let out = rig.give(NetIn::Dialed { remote });
        let handshake = one(&out);
        let (mut daemon, reply, hello) = Daemon::accept(server, &handshake);
        let hello: Request = serde_json::from_slice(&hello).unwrap();
        assert_eq!(hello.method, "hello");
        // The record's session goes with it.
        assert_eq!(hello.params["session_id"], "companion:s1");
        rig.give(NetIn::Written {
            remote,
            transfer: None,
        });
        rig.give(NetIn::Bytes {
            remote,
            bytes: reply,
        });
        assert_eq!(rig.net.link_bytes(), 0);
        // A message of each kind reaches the session.
        let bytes = daemon.send(KIND_JSON, &NOTE[..NOTE.len() - 1]);
        let events = events(rig.give(NetIn::Bytes { remote, bytes }));
        // Online now, in its row.
        let [Ev::Saw(1, incoming), Ev::Net(NetEvent::Remotes(rows))] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(incoming, "incoming");
        assert!(rows[0].online);
        let bytes = daemon.send(KIND_TERMINAL, b"frame");
        rig.give(NetIn::Bytes { remote, bytes });
        let bytes = daemon.send(KIND_BINARY, b"bin");
        rig.give(NetIn::Bytes { remote, bytes });
        let log = rig.log();
        assert!(log.ends_with(&[
            "1 incoming".to_string(),
            "1 frame 5".to_string(),
            "1 binary 3".to_string()
        ]));
        assert_eq!(rig.net.link_bytes(), (NOTE.len() - 1 + 5 + 3) as u64);
    }

    #[test]
    fn an_answer_that_names_a_session_is_kept_in_the_record() {
        let (mut rig, mut daemon, remote) = open_link();
        let answer = Response::ok(Id::Number(1), json!({"session_id": "companion:s2"}));
        let bytes = daemon.send(KIND_JSON, &serde_json::to_vec(&answer).unwrap());
        rig.give(NetIn::Bytes { remote, bytes });
        assert_eq!(
            rig.stored.lock().unwrap().list[0].session_id.as_deref(),
            Some("companion:s2")
        );
    }

    #[test]
    fn a_handshake_or_dial_that_runs_out_of_time_moves_on() {
        let (mut rig, _, _, remote) = link_rig();
        // The first dial never answers.
        let out = rig.at(CONNECT_TIMEOUT);
        assert_eq!(dials(&out), [(remote, Dial::Tcp("10.0.0.2:7347".into()))]);
        // The second's handshake never answers: none is left.
        rig.give(NetIn::Dialed { remote });
        rig.log();
        let out = rig.at(CONNECT_TIMEOUT + HANDSHAKE_TIMEOUT);
        assert!(dials(&out).is_empty());
        assert_eq!(rig.log(), ["1 disconnected 1000"]);
        assert_eq!(closes(&out), 1);
        let late = CONNECT_TIMEOUT + HANDSHAKE_TIMEOUT;
        assert_eq!(wake(&out), late + TICK);
        assert!(dials(&rig.at(late + TICK)).is_empty());
        let out = rig.at(late + secs(1));
        assert_eq!(dials(&out), [(remote, Dial::Tcp("10.0.0.1:7347".into()))]);
    }

    #[test]
    fn writes_go_one_at_a_time_control_first_then_one_chunk() {
        let (mut rig, mut daemon, remote) = open_link();
        let mut seen = Vec::new();
        let mut out = rig.input(In::Send("a"));
        // Queued behind it: two kind-2 messages and two CHUNKs, then a
        // request.
        out.extend(rig.input(In::Blob {
            control: 2,
            chunks: 2,
        }));
        out.extend(rig.input(In::Send("b")));
        for _ in 0..6 {
            let w = writes(&out);
            assert_eq!(w.len(), 1, "one write at a time");
            let (bytes, transfer) = w.into_iter().next().unwrap();
            for (kind, message) in daemon.read(&bytes) {
                let text = match u8::try_from(kind).unwrap() {
                    KIND_JSON => {
                        let r: Request = serde_json::from_slice(&message).unwrap();
                        format!("json {}", r.method)
                    }
                    _ => format!("bin {}", String::from_utf8(message).unwrap()),
                };
                seen.push((text, transfer));
            }
            out = rig.give(NetIn::Written { remote, transfer });
        }
        assert!(writes(&out).is_empty());
        assert_eq!(
            seen,
            [
                ("json a".to_string(), None),
                ("bin c0".to_string(), None),
                ("bin c1".to_string(), None),
                ("json b".to_string(), None),
                ("bin k0".to_string(), Some(7)),
                ("bin k1".to_string(), Some(7)),
            ]
        );
        // Each CHUNK written is the session's to hear.
        let log = rig.log();
        assert_eq!(
            log.iter().filter(|l| l.as_str() == "1 written 7").count(),
            2
        );
    }

    #[test]
    fn a_remote_removed_has_its_connection_closed() {
        let (mut rig, _, remote) = open_link();
        let out = rig.input(In::Net(NetInput::Unpair));
        let ends: Vec<RemoteKey> = out
            .iter()
            .filter_map(|o| match o {
                NetOut::Close { remote } => Some(*remote),
                _ => None,
            })
            .collect();
        assert_eq!(ends, [remote]);
        // With none left, the local socket comes in.
        assert_eq!(
            dials(&out),
            [(RemoteKey::Local, Dial::Unix("/nonexistent".into()))]
        );
    }

    #[test]
    fn the_handshake_written_late_is_not_taken_for_a_message() {
        let (mut rig, _, server, remote) = link_rig();
        let handshake = one(&rig.give(NetIn::Dialed { remote }));
        let (_, reply, _) = Daemon::accept(server, &handshake);
        // Open before the driver said the handshake was written.
        rig.give(NetIn::Bytes {
            remote,
            bytes: reply,
        });
        assert_eq!(writes(&rig.input(In::Send("a"))).len(), 1);
        // The handshake's: "b" still waits for "a".
        let out = rig.give(NetIn::Written {
            remote,
            transfer: None,
        });
        assert!(writes(&out).is_empty());
        assert!(writes(&rig.input(In::Send("b"))).is_empty());
        let out = rig.give(NetIn::Written {
            remote,
            transfer: None,
        });
        assert_eq!(writes(&out).len(), 1);
    }

    #[test]
    fn a_ping_gone_unanswered_closes_the_link_and_a_refresh_dials_at_once() {
        let (mut rig, mut daemon, remote) = open_link();
        // Online: the backoff starts over.
        let bytes = daemon.send(KIND_JSON, &NOTE[..NOTE.len() - 1]);
        rig.give(NetIn::Bytes { remote, bytes });
        rig.log();
        let out = rig.input(In::Close);
        assert_eq!(closes(&out), 1);
        assert_eq!(rig.log(), ["1 Close", "1 disconnected 1000"]);
        // A refresh while waiting: dialed now, from its first address.
        let out = rig.input(In::Reconnect);
        assert_eq!(dials(&out), [(remote, Dial::Tcp("10.0.0.1:7347".into()))]);
        assert_eq!(rig.log(), ["1 Reconnect", "1 connected"]);
    }

    // --- Beside the links (round 3) ----------------------------------------

    const A1: &str = "10.0.0.1:7347";
    const A2: &str = "10.0.0.2:7347";

    fn attempt() -> RemoteKey {
        RemoteKey::Attempt(1)
    }

    fn net_events(out: &[NetOut<Test>]) -> Vec<NetEvent> {
        out.iter()
            .filter_map(|o| match o {
                NetOut::Event(Ev::Net(e)) => Some(e.clone()),
                _ => None,
            })
            .collect()
    }

    fn failed(out: &[NetOut<Test>]) -> Vec<String> {
        net_events(out)
            .into_iter()
            .filter_map(|e| match e {
                NetEvent::PairFailed(why) => Some(why),
                _ => None,
            })
            .collect()
    }

    fn words_shown(out: &[NetOut<Test>]) -> NetEvent {
        net_events(out)
            .into_iter()
            .find(|e| matches!(e, NetEvent::PairingWords { .. }))
            .expect("no PairingWords")
    }

    fn closed(out: &[NetOut<Test>], remote: RemoteKey) -> bool {
        out.iter()
            .any(|o| matches!(o, NetOut::Close { remote: r } if *r == remote))
    }

    /// A pairing link for `server` at [`A1`] and [`A2`].
    fn link_text(server: &StaticKeypair, offer: Option<[u8; 16]>) -> String {
        libflankr_proto::link::PairingPayload {
            server_key: server.public,
            addresses: vec![A1.into(), A2.into()],
            offer,
        }
        .encode()
        .unwrap()
    }

    /// The daemon's side of a pairing request.
    struct PairDaemon {
        session: PairSession,
    }

    impl PairDaemon {
        /// Reads the request (after the mode byte); gives the device's key.
        fn read(server: StaticKeypair, request: &[u8]) -> (PairDaemon, [u8; 32]) {
            let mut session = PairSession::new(&FLANKR_PROFILE, server).unwrap();
            session.handle_input(&request[1..]).unwrap();
            let mut daemon = PairDaemon { session };
            let key = daemon
                .outputs()
                .into_iter()
                .find_map(|o| match o {
                    PairOutput::Event(PairEvent::Request { key, .. }) => Some(key),
                    _ => None,
                })
                .expect("no request");
            (daemon, key)
        }

        fn outputs(&mut self) -> Vec<PairOutput> {
            std::iter::from_fn(|| self.session.poll_output()).collect()
        }

        fn bytes(&mut self) -> Vec<u8> {
            let mut bytes = Vec::new();
            for o in self.outputs() {
                if let PairOutput::Transmit(b) = o {
                    bytes.extend(b);
                }
            }
            bytes
        }

        fn ack(&mut self, ack: PairAck) -> Vec<u8> {
            self.session.ack(ack).unwrap();
            self.bytes()
        }

        fn result(&mut self, result: PairResult) -> Vec<u8> {
            self.session.result(result).unwrap();
            self.bytes()
        }
    }

    pub(crate) const OFFER: [u8; 16] = [7; 16];

    /// A pairing request sent and read by the daemon at [`A1`].
    fn requested() -> (Rig, PairDaemon, [u8; 32], StaticKeypair) {
        let server = generate_keypair().unwrap();
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        let out = rig.input(In::Net(NetInput::Pair(link_text(&server, Some(OFFER)))));
        assert_eq!(dials(&out), [(attempt(), Dial::Tcp(A1.into()))]);
        let request = one(&rig.give(NetIn::Dialed { remote: attempt() }));
        let copy = StaticKeypair {
            private: server.private,
            public: server.public,
        };
        let (daemon, device) = PairDaemon::read(server, &request);
        (rig, daemon, device, copy)
    }

    #[test]
    fn pairing_shows_the_words_and_adds_the_remote_once_it_is_confirmed() {
        let server = generate_keypair().unwrap();
        let public = server.public;
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        let out = rig.input(In::Net(NetInput::Pair(link_text(&server, Some(OFFER)))));
        assert_eq!(dials(&out), [(attempt(), Dial::Tcp(A1.into()))]);
        // The first is not reached: the second.
        let out = rig.give(NetIn::DialFailed {
            remote: attempt(),
            error: "refused".into(),
        });
        assert_eq!(dials(&out), [(attempt(), Dial::Tcp(A2.into()))]);
        let request = one(&rig.give(NetIn::Dialed { remote: attempt() }));
        let (mut daemon, device) = PairDaemon::read(server, &request);
        let bytes = daemon.ack(PairAck::Accepted {
            expires_in_secs: 300,
        });
        let out = rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        assert_eq!(
            words_shown(&out),
            NetEvent::PairingWords {
                server: "10.0.0.1".into(),
                address: A2.into(),
                words: Some(link::pairing_words_text(&public, &OFFER, &device)),
                fingerprint: link::fingerprint_words_text(&public),
                fingerprint_hex: crate::keys::fingerprint_hex(&public),
                expires_in_secs: Some(300),
                fallback: None,
            }
        );
        // The same link again shows them again.
        let out = rig.input(In::Net(NetInput::Pair(link_text(
            &StaticKeypair {
                private: [0; 32],
                public,
            },
            Some(OFFER),
        ))));
        assert!(dials(&out).is_empty());
        assert!(matches!(words_shown(&out), NetEvent::PairingWords { .. }));
        // Confirmed on the daemon: listed, in use, and its link dials.
        let bytes = daemon.result(PairResult::Added);
        let out = rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        let id = RemoteId::of(&public);
        assert!(net_events(&out).contains(&NetEvent::Paired {
            name: "test".into()
        }));
        assert!(closed(&out, attempt()));
        assert!(closed(&out, RemoteKey::Local));
        assert_eq!(dials(&out), [(RemoteKey::Remote(id), Dial::Tcp(A1.into()))]);
        let stored = rig.stored.lock().unwrap().clone();
        assert_eq!(stored.active, Some(id));
        assert_eq!(stored.list[0].paired_at, Some(1_000));
        // The key made for it is kept.
        let held = rig.held.lock().unwrap();
        assert!(held.contains_key(&stored.list[0].key_name));
    }

    #[test]
    fn a_refused_or_unanswered_request_ends_with_the_old_words_and_its_key_deleted() {
        let (mut rig, mut daemon, _, _) = requested();
        let bytes = daemon.ack(PairAck::Refused(PairRefusal::WrongOffer));
        let out = rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        assert_eq!(
            failed(&out),
            [
                "10.0.0.1 refused the request: the link is not from its current flankr pair \
              run; run flankr pair again"
            ]
        );
        assert!(rig.held.lock().unwrap().is_empty());
        // Held, then no answer within the offer's time and the grace.
        let (mut rig, mut daemon, _, _) = requested();
        let bytes = daemon.ack(PairAck::Accepted { expires_in_secs: 5 });
        rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        assert!(failed(&rig.at(secs(14))).is_empty());
        let out = rig.at(secs(15));
        assert_eq!(
            failed(&out),
            ["10.0.0.1 did not answer in time; run flankr pair again"]
        );
        assert!(closed(&out, attempt()));
        assert!(rig.held.lock().unwrap().is_empty());
        // Not confirmed on the daemon.
        let (mut rig, mut daemon, _, _) = requested();
        let mut bytes = daemon.ack(PairAck::Accepted {
            expires_in_secs: 300,
        });
        bytes.extend(daemon.result(PairResult::Refused));
        let out = rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        assert_eq!(
            failed(&out),
            ["not confirmed on 10.0.0.1: nothing was added"]
        );
        // The connection closed before the answer.
        let (mut rig3, mut daemon3, _, _) = requested();
        let bytes = daemon3.ack(PairAck::Accepted {
            expires_in_secs: 300,
        });
        rig3.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        let out = rig3.give(NetIn::Closed { remote: attempt() });
        assert_eq!(
            failed(&out),
            ["10.0.0.1 closed the connection before the pairing was confirmed"]
        );
    }

    #[test]
    fn a_request_no_daemon_answers_falls_back_to_the_device_code_only_if_tcp_opened() {
        // Nothing reached: unreachable, no device code.
        let server = generate_keypair().unwrap();
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        rig.input(In::Net(NetInput::Pair(link_text(&server, Some(OFFER)))));
        for _ in 0..2 {
            let out = rig.give(NetIn::DialFailed {
                remote: attempt(),
                error: "refused".into(),
            });
            if let Some(NetEvent::PairUnreachable { server, addresses }) =
                net_events(&out).into_iter().next()
            {
                assert_eq!(server, "10.0.0.1");
                assert_eq!(addresses, [A1, A2]);
                assert!(rig.held.lock().unwrap().is_empty());
                break;
            }
        }
        // Opened, then closed with no answer (not taking requests): the
        // device code.
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        rig.input(In::Net(NetInput::Pair(link_text(&server, Some(OFFER)))));
        rig.give(NetIn::Dialed { remote: attempt() });
        rig.give(NetIn::Closed { remote: attempt() });
        rig.give(NetIn::Dialed { remote: attempt() });
        let out = rig.give(NetIn::Closed { remote: attempt() });
        let NetEvent::PairingWords {
            words,
            expires_in_secs,
            fallback: Some(fallback),
            address,
            ..
        } = words_shown(&out)
        else {
            panic!("no fallback");
        };
        assert!(fallback.code.starts_with("flankrkey1"));
        assert!(!fallback.replace);
        assert!(words.is_some());
        assert_eq!((address.as_str(), expires_in_secs), (A1, None));
        assert_eq!(dials(&out), [(attempt(), Dial::Tcp(A1.into()))]);
    }

    #[test]
    fn the_device_code_probe_tries_every_two_seconds_until_its_hello_is_answered() {
        let server = generate_keypair().unwrap();
        let public = server.public;
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        // A link with no offer: the device code at once.
        let out = rig.input(In::Net(NetInput::Pair(link_text(&server, None))));
        let NetEvent::PairingWords {
            words, fallback, ..
        } = words_shown(&out)
        else {
            unreachable!()
        };
        assert_eq!(words, None);
        assert!(fallback.is_some());
        // The daemon does not know the key yet.
        for _ in 0..2 {
            rig.give(NetIn::DialFailed {
                remote: attempt(),
                error: "refused".into(),
            });
        }
        assert!(dials(&rig.at(Duration::from_millis(1_999))).is_empty());
        let out = rig.at(secs(2));
        assert_eq!(dials(&out), [(attempt(), Dial::Tcp(A1.into()))]);
        let handshake = one(&rig.give(NetIn::Dialed { remote: attempt() }));
        let (mut daemon, reply, hello) = Daemon::accept(server, &handshake);
        let hello: Request = serde_json::from_slice(&hello).unwrap();
        assert_eq!(hello.method, "hello");
        assert_eq!(hello.params["client"], "test");
        rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes: reply,
        });
        let answer = Response::ok(Id::Number(1), json!({}));
        let bytes = daemon.send(KIND_JSON, &serde_json::to_vec(&answer).unwrap());
        let out = rig.give(NetIn::Bytes {
            remote: attempt(),
            bytes,
        });
        assert!(net_events(&out).contains(&NetEvent::Paired {
            name: "test".into()
        }));
        assert_eq!(
            rig.stored.lock().unwrap().active,
            Some(RemoteId::of(&public))
        );
    }

    #[test]
    fn the_device_code_probe_gives_up_when_its_window_ends() {
        let server = generate_keypair().unwrap();
        let (mut rig, _) = setup(Vec::new(), HashMap::new());
        rig.input(In::Net(NetInput::Pair(link_text(&server, None))));
        for _ in 0..2 {
            rig.give(NetIn::DialFailed {
                remote: attempt(),
                error: "refused".into(),
            });
        }
        // Past the window: one more try, then the end.
        rig.at(secs(600));
        for _ in 0..2 {
            let out = rig.give(NetIn::DialFailed {
                remote: attempt(),
                error: "refused".into(),
            });
            if !failed(&out).is_empty() {
                assert_eq!(
                    failed(&out),
                    ["10.0.0.1 did not accept this phone's code in time; pair again"]
                );
                assert!(rig.held.lock().unwrap().is_empty());
                return;
            }
        }
        panic!("it did not give up");
    }

    #[test]
    fn cancelling_ends_the_pairing_and_deletes_its_key() {
        let (mut rig, _, _, _) = requested();
        assert_eq!(rig.held.lock().unwrap().len(), 1);
        let out = rig.input(In::Net(NetInput::CancelPairing));
        assert!(closed(&out, attempt()));
        assert!(rig.held.lock().unwrap().is_empty());
        // What comes of it after is nothing.
        let out = rig.give(NetIn::Closed { remote: attempt() });
        assert!(net_events(&out).is_empty());
    }

    #[test]
    fn a_link_for_a_listed_remote_checks_its_new_addresses_before_saving_them() {
        let (mut rig, _, server, _) = link_rig();
        let id = rig.a;
        let new = |key: [u8; 32]| {
            libflankr_proto::link::PairingPayload {
                server_key: key,
                addresses: vec!["10.0.0.3:7347".into()],
                offer: Some(OFFER),
            }
            .encode()
            .unwrap()
        };
        let check = RemoteKey::Attempt(1);
        let out = rig.input(In::Net(NetInput::Pair(new(server.public))));
        assert_eq!(dials(&out), [(check, Dial::Tcp("10.0.0.3:7347".into()))]);
        let handshake = one(&rig.give(NetIn::Dialed { remote: check }));
        let (mut daemon, reply, _) = Daemon::accept(server, &handshake);
        rig.give(NetIn::Bytes {
            remote: check,
            bytes: reply,
        });
        let answer = Response::ok(Id::Number(1), json!({}));
        let bytes = daemon.send(KIND_JSON, &serde_json::to_vec(&answer).unwrap());
        let out = rig.give(NetIn::Bytes {
            remote: check,
            bytes,
        });
        assert!(net_events(&out).contains(&NetEvent::RemoteUpdated {
            id,
            name: "10.0.0.3".into()
        }));
        assert_eq!(
            rig.stored.lock().unwrap().list[0].addresses,
            ["10.0.0.3:7347"]
        );
        // Not reached: unchanged, in the old words.
        let (mut rig, _, server, _) = link_rig();
        rig.input(In::Net(NetInput::Pair(new(server.public))));
        assert!(failed(&rig.at(HANDSHAKE_TIMEOUT - TICK)).is_empty());
        let out = rig.at(HANDSHAKE_TIMEOUT);
        assert_eq!(
            failed(&out),
            [
                "m1 was not reached at the addresses in the link, so its addresses are \
              unchanged"
            ]
        );
        assert_eq!(rig.stored.lock().unwrap().list[0].addresses, [A1, A2]);
    }

    /// Two remotes, the second not in use and with this phone's key.
    fn revoke_rig() -> (Rig, StaticKeypair) {
        let server = generate_keypair().unwrap();
        let phone = generate_keypair().unwrap();
        let second = ServerRecord::new("m2", server.public, vec![A2.into()]);
        let mut keys: HashMap<String, Arc<dyn StaticKey>> = HashMap::new();
        keys.insert(second.key_name.clone(), Arc::new(phone));
        let (rig, _) = setup(vec![record(1), second], keys);
        (rig, server)
    }

    #[test]
    fn a_remote_not_in_use_is_asked_to_forget_this_phone_before_it_goes() {
        let (mut rig, server) = revoke_rig();
        let b = rig.b;
        let revoke = RemoteKey::Attempt(1);
        let out = rig.input(In::Net(NetInput::RemoveRemote(b)));
        assert_eq!(dials(&out), [(revoke, Dial::Tcp(A2.into()))]);
        assert!(net_events(&out).is_empty());
        let handshake = one(&rig.give(NetIn::Dialed { remote: revoke }));
        let (mut daemon, reply, _) = Daemon::accept(server, &handshake);
        rig.give(NetIn::Bytes {
            remote: revoke,
            bytes: reply,
        });
        // `hello` answered: `link.unpair`.
        let answer = Response::ok(Id::Number(1), json!({}));
        let bytes = daemon.send(KIND_JSON, &serde_json::to_vec(&answer).unwrap());
        let out = rig.give(NetIn::Bytes {
            remote: revoke,
            bytes,
        });
        let unpair = one(&out);
        let [(_, request)] = &daemon.read(&unpair)[..] else {
            panic!("one message");
        };
        let request: Request = serde_json::from_slice(request).unwrap();
        assert_eq!(request.method, "link.unpair");
        assert_eq!(request.id, Id::Number(2));
        let answer = Response::ok(Id::Number(2), json!({}));
        let bytes = daemon.send(KIND_JSON, &serde_json::to_vec(&answer).unwrap());
        let out = rig.give(NetIn::Bytes {
            remote: revoke,
            bytes,
        });
        assert!(net_events(&out).contains(&NetEvent::RemoteRemoved {
            id: b,
            name: "m2".into(),
            daemon: true
        }));
        assert!(closed(&out, revoke));
        assert_eq!(rig.stored.lock().unwrap().list.len(), 1);
        // Not reached in time: removed here only.
        let (mut rig, _) = revoke_rig();
        let b = rig.b;
        rig.input(In::Net(NetInput::RemoveRemote(b)));
        let removed = |out: &[NetOut<Test>]| {
            net_events(out)
                .into_iter()
                .any(|e| matches!(e, NetEvent::RemoteRemoved { .. }))
        };
        assert!(!removed(&rig.at(HANDSHAKE_TIMEOUT - TICK)));
        let out = rig.at(HANDSHAKE_TIMEOUT);
        assert!(net_events(&out).contains(&NetEvent::RemoteRemoved {
            id: b,
            name: "m2".into(),
            daemon: false
        }));
        // Open late and never answered: the whole of it is bounded.
        let (mut rig, server) = revoke_rig();
        let b = rig.b;
        rig.input(In::Net(NetInput::RemoveRemote(b)));
        let handshake = one(&rig.give(NetIn::Dialed { remote: revoke }));
        let (_daemon, reply, _) = Daemon::accept(server, &handshake);
        rig.at(secs(9));
        rig.give(NetIn::Bytes {
            remote: revoke,
            bytes: reply,
        });
        assert!(!removed(&rig.at(REVOKE_TIMEOUT - TICK)));
        let out = rig.at(REVOKE_TIMEOUT);
        assert!(net_events(&out).contains(&NetEvent::RemoteRemoved {
            id: b,
            name: "m2".into(),
            daemon: false
        }));
        assert!(closed(&out, revoke));
    }
}
