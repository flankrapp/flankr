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
//! Built in rounds (step 7). This one has the sessions, routing, the
//! remotes and their links' bookkeeping. The connections themselves (the
//! link and the local socket, its writes, backoff), pairing and the
//! revoke probe come in the next two: until then no link is open, what a
//! session sends is dropped, and a remote that is not in use is removed
//! here only.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use libflankr_proto::Incoming;
use libflankr_proto::common::AgentInfo;

use crate::Output;
use crate::keys::{KeyStore, RemoteId, RemoteInfo, Remotes};
use crate::remote_state::{LastSession, RemoteStore};
use crate::terminal::Terminals;

/// How often each session is told the time.
pub const TICK: Duration = Duration::from_millis(250);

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
    /// A [`NetOut::Dial`] connected.
    Dialed { remote: RemoteKey },
    /// A [`NetOut::Dial`] reached nothing.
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

/// What [`Net`] asks of the driver, in order.
pub enum NetOut<S: Session> {
    /// Connect `remote` to `to`, then give [`NetIn::Dialed`] or
    /// [`NetIn::DialFailed`].
    Dial { remote: RemoteKey, to: Dial },
    /// Write `bytes` on `remote`'s connection, then give
    /// [`NetIn::Written`] with `transfer`.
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
}

/// Where a link's connection stands.
enum LinkConn {
    /// Not connected: the next attempt is at this time.
    // Read once links dial (the next round of the plan's step 7).
    #[allow(dead_code)]
    Waiting(Duration),
}

impl<S: Session> LinkSlot<S> {
    /// An attempt or a connection is under way.
    fn busy(&self) -> bool {
        !matches!(self.conn, LinkConn::Waiting(_))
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
        }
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
                // As an interval that is delayed when it falls behind.
                if self.now >= self.next_tick {
                    self.next_tick = self.now + TICK;
                    self.tick_all();
                }
            }
            // The connections are the next round's (the plan's step 7).
            NetIn::Dialed { remote }
            | NetIn::DialFailed { remote, .. }
            | NetIn::Bytes { remote, .. }
            | NetIn::Written { remote, .. }
            | NetIn::Closed { remote } => {
                log::debug!("net: nothing is connected yet ({remote:?})");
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
        self.out.push(NetOut::WakeAt(self.next_tick));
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
            });
        }
    }

    /// Closes the links no longer wanted, and their states.
    fn drop_links(&mut self) {
        let wanted = self.wanted();
        self.links.retain(|l| wanted.contains(&l.key));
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
            // Pairing is round 3's (the plan's step 7).
            NetInput::Pair(_) => {
                log::warn!("pairing: not yet in the sans-IO machine");
                None
            }
            NetInput::CancelPairing => None,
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
        if self.remotes.active == Some(id) {
            log::info!("remotes: removing {} (in use)", record.name);
            return Some(id);
        }
        log::info!(
            "remotes: removing {}; asking it to forget this phone",
            record.name
        );
        // The revoke probe is round 3's (the plan's step 7): until then
        // it is removed here only, as when this phone has no key for it.
        // It ends after what this input gave, as a probe's end does.
        self.revoked.push_back((id, false));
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
        while let Some((key, outputs)) = self.pending.pop_front() {
            self.carry_out(key, outputs);
            self.send_binary(key);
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
        // Writing is round 2's (the plan's step 7): no link is open yet.
        log::debug!(
            "not connected: {} binary message(s) dropped",
            messages.len()
        );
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
                // Closing is round 2's: no link is open yet.
                Output::Close(reason) => {
                    log::debug!("not connected: nothing to close ({reason})");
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
            // Writing is round 2's (the plan's step 7): no link is open
            // yet.
            log::debug!(
                "not connected: a message to the daemon dropped ({} bytes)",
                message.len()
            );
        }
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
mod tests {
    use std::sync::Mutex;

    use libflankr_proto::link::StaticKey;

    use super::*;
    use crate::keys::ServerRecord;

    /// What the test sessions were told, in order, as `"<n> <what>"`.
    #[derive(Default)]
    struct Log {
        next: usize,
        lines: Vec<String>,
    }

    type Shared = Arc<Mutex<Log>>;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum In {
        Net(NetInput),
        To(RemoteId, Box<In>),
        Setting(u8),
        Drawer(bool),
        Mic(bool),
        Say(&'static str),
        Plugin,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Ev {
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
    struct Test {
        n: usize,
        log: Shared,
        terminals: Arc<Terminals>,
        session_id: Option<String>,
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
                In::Say(_) | In::Plugin => Route::Active(input),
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
            vec![Output::Event(Ev::Saw(self.n, what))]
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
            Vec::new()
        }

        fn disconnected(&mut self, _: u32) -> Vec<Output<Ev>> {
            Vec::new()
        }

        fn incoming(&mut self, _: Incoming) -> Vec<Output<Ev>> {
            Vec::new()
        }

        fn terminal_frame(&mut self, _: &[u8]) -> Vec<Output<Ev>> {
            Vec::new()
        }

        fn binary(&mut self, _: &[u8]) -> Vec<Output<Ev>> {
            Vec::new()
        }

        fn binary_written(&mut self, _: u32) -> Vec<Output<Ev>> {
            Vec::new()
        }

        fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)> {
            Vec::new()
        }

        fn terminals(&self) -> &Arc<Terminals> {
            &self.terminals
        }

        fn trade_terminals(&mut self, other: &mut Test) {
            self.terminals.swap_with(&other.terminals);
            std::mem::swap(&mut self.terminals, &mut other.terminals);
        }

        fn online(&self) -> bool {
            false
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

    /// Keys in memory: the remotes list, and no static keys.
    #[derive(Default)]
    struct Keys {
        remotes: Arc<Mutex<Remotes>>,
    }

    impl KeyStore for Keys {
        fn remotes(&mut self) -> Result<Remotes, String> {
            Ok(self.remotes.lock().unwrap().clone())
        }

        fn set_remotes(&mut self, remotes: &Remotes) -> Result<(), String> {
            *self.remotes.lock().unwrap() = remotes.clone();
            Ok(())
        }

        fn static_key(&mut self, _: &str) -> Result<Option<Arc<dyn StaticKey>>, String> {
            Ok(None)
        }

        fn generate_static_key(&mut self, _: &str) -> Result<Arc<dyn StaticKey>, String> {
            Err("no keys here".into())
        }

        fn delete_static_key(&mut self, _: &str) -> Result<(), String> {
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
    }

    /// `Net` with `count` remotes paired (0 to 2), the first active.
    fn rig(count: usize) -> (Rig, Vec<Ev>) {
        let (a, b) = (record(1), record(2));
        let mut remotes = Remotes::default();
        remotes.list = [a.clone(), b.clone()].into_iter().take(count).collect();
        remotes.active = remotes.list.first().map(|r| r.id);
        let stored = Arc::new(Mutex::new(remotes));
        let keys = Keys {
            remotes: Arc::clone(&stored),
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
        let mut net = Net::new(config, Arc::clone(&log), Box::new(keys));
        let events = events(net.start(Duration::ZERO, 1_000));
        let rig = Rig {
            net,
            log,
            stored,
            a: a.id,
            b: b.id,
        };
        (rig, events)
    }

    impl Rig {
        fn send(&mut self, input: In) -> Vec<Ev> {
            events(self.net.handle(NetIn::Input(input)))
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
}
