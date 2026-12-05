//! The connection's state that every client needs
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, decision 11):
//! request ids and the replies awaited, `hello`, and what the daemon says
//! it offers.
//!
//! [`Core`] is sans-IO, as a client's own state is. The client sends what
//! [`hello_request`](Core::hello_request) and [`request`](Core::request)
//! make, and gives every message from the daemon to
//! [`incoming`](Core::incoming), which handles what is the connection's
//! and [`Routed`]s the rest back: a reply to one of the client's own
//! requests with the tag it was sent with, or a notification.
//!
//! It also keeps the link alive: after [`PING_IDLE`] with nothing from the
//! daemon ([`PING_IDLE_BACKGROUND`] in the background) a `ping`, and with
//! no answer in [`PING_WAIT`] the connection is closed, to be made again.
//! The clock comes in as data, through [`tick`](Core::tick).
//!
//! It keeps the daemon's plugins and the plugin calls awaiting their
//! `plugin.result` (plan 20261028_04): [`plugin_call`](Core::plugin_call)
//! and [`plugin_set_enabled`](Core::plugin_set_enabled) make the requests,
//! and their answers, `plugin.result` and `plugin.notify` come back as
//! [`CoreEvent`]s.
//!
//! It drives the terminals the app reads ([`Terminals`]), with every
//! `terminal.*` request and its answer and the link's terminal frames, and
//! the binary transfers ([`Blobs`]) on connecting, `hello`,
//! `server.capabilities`, the clock, the link's kind-2 messages and
//! closing. The client reaches [`Blobs`] itself for what its user does
//! (attaching, asking for a file), and maps its [`BlobOutput`]s as it
//! maps [`CoreEvent::Blob`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use libflankr_proto::common::{self, PingParams, methods, protocols};
use libflankr_proto::companion::{
    self, HelloParams, HelloResult, LlmInfo, PluginCall, PluginInfo, PluginNotify, PluginResult,
    PluginSetEnabledParams, PluginSetEnabledResult, ServerCapabilities,
};
use libflankr_proto::envelope::codes;
use libflankr_proto::{ErrorObject, Id, Incoming, Notification, Request};
use serde_json::Value;

use crate::Output;
use crate::blob::{BlobOutput, Blobs};
use crate::terminal::{Act, MouseEvent, Terminals};

/// How long the link may be quiet before a `ping`, and how long the ping
/// may go unanswered before the link is closed and made again.
pub const PING_IDLE: Duration = Duration::from_secs(30);
/// The ping's quiet spell while the app is in the background: under the
/// usual NAT and carrier idle timeouts, so the one socket survives, but
/// rare enough to let the radio sleep.
pub const PING_IDLE_BACKGROUND: Duration = Duration::from_secs(270);
pub const PING_WAIT: Duration = Duration::from_secs(10);
/// How long the ping sent on coming back to the front may go unanswered:
/// short, because a socket that slept (or was frozen by the system) is
/// often dead, and the view would sit stale until it was found out.
pub const PING_WAIT_RESUME: Duration = Duration::from_secs(3);

/// Where the connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Offline,
    /// Connected; `hello` not yet answered.
    Greeting,
    Online,
}

/// What a request was sent for: the connection's own, or the client's,
/// with its tag.
#[derive(Debug)]
enum Sent<T> {
    Hello,
    Ping,
    /// `plugin.call` to `ns`, with the device's `id` if it has one.
    PluginCall {
        ns: String,
        id: Option<u64>,
    },
    /// `plugin.set_enabled` of `ns`.
    PluginSetEnabled {
        ns: String,
    },
    /// `terminal.open` of this session.
    TerminalOpen(String),
    /// `terminal.close`.
    TerminalClose,
    /// `terminal.input_arm` of this session.
    TerminalArm(String),
    /// `terminal.input` of this session.
    TerminalInput(String),
    /// `terminal.scroll` of this session.
    TerminalScroll(String),
    /// `terminal.resize` of this session.
    TerminalResize(String),
    /// `terminal.mouse` of this session.
    TerminalMouse(String),
    /// `terminal.choice_tap` of this session.
    TerminalChoiceTap(String),
    /// `terminal.paste` into this session's terminal, of these images.
    TerminalPaste {
        images: Vec<u8>,
    },
    Session(T),
}

/// What [`Core::incoming`] made of a message.
#[derive(Debug, PartialEq)]
pub enum Routed<T> {
    /// Handled here; these are for the client to carry out, in order:
    /// its events, and the requests and notifications to send.
    Handled(Vec<Output<CoreEvent>>),
    /// A reply to one of the client's own requests: its tag, and its
    /// result (`null` when the daemon sent none) or its error.
    Reply {
        tag: T,
        result: Result<Value, ErrorObject>,
    },
    /// A notification `Core` does not handle.
    Notification(Notification),
}

/// What `Core` handled that the client acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum CoreEvent {
    /// `hello` was answered: the connection is up. Its server name and
    /// what it offers are kept ([`Core::server`], [`Core::capabilities`]).
    /// What follows applies the binary transfers and the terminal mode it
    /// offers, then [`CoreEvent::Ready`].
    Hello(Box<HelloResult>),
    /// What `hello` offers is applied: the client's own requests for the
    /// new connection may follow.
    Ready,
    /// `hello` was refused: close the connection.
    HelloRefused(ErrorObject),
    /// `hello`'s result did not read, for this reason: close the
    /// connection.
    HelloUnreadable(String),
    /// `server.capabilities`: what the daemon offers changed. Kept in
    /// [`Core::capabilities`], and its plugins in [`Core::plugins`].
    Capabilities(ServerCapabilities),
    /// A line to show: a refused `plugin.set_enabled`.
    Error(String),
    /// The daemon's plugins, as they now stand: after
    /// `plugin.set_enabled`, written or refused.
    Plugins(Vec<PluginInfo>),
    /// A plugin call's answer, by its `ns` and `id`: the plugin's, the
    /// daemon's refusal, or `CANCELLED` when the connection closed first.
    PluginResult(PluginResult),
    /// A plugin's notification during a call.
    PluginNotify(PluginNotify),
    /// What the binary transfers have to say.
    Blob(BlobOutput),
    /// What the terminals have to say.
    Terminal(TerminalEvent),
}

/// What the terminals have to say beyond what [`Terminals`] shows.
#[derive(Debug, Clone, PartialEq)]
pub enum TerminalEvent {
    /// A terminal request that could not be made or was refused, in a
    /// line for the user.
    Error(String),
    /// `session`'s terminal is armed for the paste that waited for it
    /// ([`Core::terminal_paste`]). `Core` does not send it: the client
    /// pastes `text` or `images` with [`Core::terminal_paste`] into the
    /// session it shows now, or says why it cannot.
    PasteArmed {
        session: String,
        text: Option<String>,
        images: Vec<u8>,
    },
}

/// What the daemon offers, as last told by `hello` or
/// `server.capabilities`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    /// What its `[llm]` makes available; both from a daemon that does not
    /// say (plan 20261027_02, decision 7).
    pub llm: LlmInfo,
    /// The terminal mode; `None`: none.
    pub terminal: Option<companion::TerminalInfo>,
    /// Binary transfers; `None`: none.
    pub blob: Option<companion::BlobInfo>,
}

impl Default for Capabilities {
    fn default() -> Self {
        Capabilities {
            llm: LlmInfo::available(),
            terminal: None,
            blob: None,
        }
    }
}

/// One connection's state, with `T` the tag a client sends its own
/// requests with.
#[derive(Debug)]
pub struct Core<T> {
    /// The name given in `hello`.
    client: String,
    next_request: i64,
    /// The replies awaited on this connection.
    sent: HashMap<Id, Sent<T>>,
    /// The server's name, from the last `hello`.
    server: String,
    capabilities: Capabilities,
    link: Link,
    /// The driver's clock, as last told.
    now: Duration,
    /// When anything last came from the daemon, and when a `ping` went
    /// unanswered so far.
    last_heard: Duration,
    ping_sent: Option<Duration>,
    /// How long the ping in `ping_sent` may go unanswered.
    ping_wait: Duration,
    /// The daemon's plugins, as last told (plan 20261028_04).
    plugins: Vec<PluginInfo>,
    /// The plugin calls with an `id` sent on this connection whose
    /// `plugin.result` has not come, as `(ns, id)`.
    plugin_waiting: Vec<(String, u64)>,
    /// The terminals, shared with the app (plan 20261027_07, step 4).
    terminals: Arc<Terminals>,
    /// A paste waiting for its terminal's arm (plan 20261103_01, decision
    /// 2): the session, the text and the images.
    paste_after_arm: Option<(String, Option<String>, Vec<u8>)>,
    /// Binary transfers (plan 20261028_05, step 7).
    blobs: Blobs,
}

/// What `Core` gives its client to carry out.
type Outs = Vec<Output<CoreEvent>>;

/// A transfer's output as `Core`'s.
fn blob(o: BlobOutput) -> Output<CoreEvent> {
    Output::Event(CoreEvent::Blob(o))
}

impl<T> Core<T> {
    /// A client that calls itself `client` in `hello`, keeping its
    /// terminals in `terminals`, which the app reads from its own thread.
    pub fn new(client: impl Into<String>, terminals: Arc<Terminals>) -> Self {
        Core {
            client: client.into(),
            next_request: 1,
            sent: HashMap::new(),
            server: String::new(),
            capabilities: Capabilities::default(),
            link: Link::Offline,
            now: Duration::ZERO,
            last_heard: Duration::ZERO,
            ping_sent: None,
            ping_wait: PING_WAIT,
            plugins: Vec::new(),
            plugin_waiting: Vec::new(),
            terminals,
            paste_after_arm: None,
            blobs: Blobs::new(),
        }
    }

    /// The terminals, as the app reads them.
    pub fn terminals(&self) -> &Arc<Terminals> {
        &self.terminals
    }

    /// Trades the terminals of `self` and `other`, contents and all, so
    /// that the [`Terminals`] the app reads stays the same object while it
    /// moves to the remote coming into use: each keeps its own daemon's
    /// terminal mode and terminals in what it then holds.
    pub fn trade_terminals(&mut self, other: &mut Core<T>) {
        self.terminals.swap_with(&other.terminals);
        std::mem::swap(&mut self.terminals, &mut other.terminals);
    }

    /// The binary transfers.
    pub fn blobs(&self) -> &Blobs {
        &self.blobs
    }

    /// The binary transfers, for what the client's user does: its outputs
    /// are the client's to carry out.
    pub fn blobs_mut(&mut self) -> &mut Blobs {
        &mut self.blobs
    }

    fn hello_params(&self, session_id: Option<&str>) -> HelloParams {
        HelloParams {
            protocol: protocols::COMPANION.to_string(),
            version: companion::VERSION,
            client: self.client.clone(),
            session_id: session_id.map(str::to_string),
        }
    }

    /// This connection's `hello`, continuing `session_id` if given; its
    /// answer comes back from [`incoming`](Core::incoming) as
    /// [`CoreEvent::Hello`].
    pub fn hello_request(&mut self, session_id: Option<&str>) -> Request {
        let params = self.hello_params(session_id);
        self.send(methods::HELLO, params, Sent::Hello)
    }

    /// The `hello` a pairing probe sends to a remote beside the open
    /// connection: id 1, no session, and nothing awaited here (plan
    /// 20261028_01, decision 10).
    pub fn probe_hello_request(&self) -> Request {
        Request::new(Id::Number(1), methods::HELLO, self.hello_params(None))
    }

    /// A request of the client's own; its answer comes back from
    /// [`incoming`](Core::incoming) as [`Routed::Reply`] with `tag`.
    pub fn request(&mut self, method: &str, params: impl serde::Serialize, tag: T) -> Request {
        self.send(method, params, Sent::Session(tag))
    }

    fn send(&mut self, method: &str, params: impl serde::Serialize, sent: Sent<T>) -> Request {
        let id = Id::Number(self.next_request);
        self.next_request += 1;
        self.sent.insert(id.clone(), sent);
        Request::new(id, method, params)
    }

    /// Stops waiting for the answer to request `id`: its answer, if one
    /// comes, is to no request. The tag it was sent with, if it was one of
    /// the client's.
    pub fn forget(&mut self, id: &Id) -> Option<T> {
        match self.sent.remove(id)? {
            Sent::Session(tag) => Some(tag),
            _ => None,
        }
    }

    /// A connection was made at `now`: nothing of the last one's is
    /// awaited, and the link counts as just heard from.
    pub fn connected(&mut self, now: Duration) {
        self.link = Link::Greeting;
        self.sent.clear();
        self.blobs.connected();
        self.now = self.now.max(now);
        self.last_heard = self.now;
        self.ping_sent = None;
    }

    /// The connection closed: nothing is awaited, and nothing is pinged.
    /// Plugin calls waiting for their answer get none: they are cancelled,
    /// so the device half is not left waiting. Terminals are opened again
    /// on the next connection. Downloads fail; uploads start again on the
    /// next connection.
    pub fn disconnected(&mut self) -> Vec<Output<CoreEvent>> {
        self.link = Link::Offline;
        self.sent.clear();
        let mut out: Outs = std::mem::take(&mut self.plugin_waiting)
            .into_iter()
            .map(|(ns, id)| {
                Output::Event(CoreEvent::PluginResult(plugin_error(
                    ns,
                    id,
                    codes::CANCELLED,
                    "the connection closed",
                )))
            })
            .collect();
        self.terminals.update(|b| ((), b.disconnected()));
        let mut b = Vec::new();
        self.blobs.disconnected(&mut b);
        out.extend(b.into_iter().map(blob));
        out
    }

    /// The daemon's plugins, as last told: empty before the first `hello`
    /// and from a daemon without plugins.
    pub fn plugins(&self) -> &[PluginInfo] {
        &self.plugins
    }

    /// `call` as `plugin.call`, or `Err` when it is refused at once:
    /// offline, with a malformed `ns` or `method`, or with `params` over
    /// [`PLUGIN_MAX_BYTES`](companion::PLUGIN_MAX_BYTES) (plan 20261028_04,
    /// 3.2 items 2 and 3). A call with an `id` is answered as
    /// [`CoreEvent::PluginResult`], also when refused: the `Err` holds it
    /// then. One without is answered by nothing.
    pub fn plugin_call(&mut self, call: PluginCall) -> Result<Request, Vec<CoreEvent>> {
        let refusal = if self.link != Link::Online {
            Some((codes::UNAVAILABLE, "not connected to flankr".to_string()))
        } else if !companion::is_plugin_ns(&call.ns) {
            Some((codes::INVALID_PARAMS, "a malformed plugin name".to_string()))
        } else if !companion::is_plugin_method(&call.method) {
            Some((
                codes::INVALID_PARAMS,
                "a malformed plugin method".to_string(),
            ))
        } else if serde_json::to_vec(&call.params).map_or(usize::MAX, |b| b.len())
            > companion::PLUGIN_MAX_BYTES
        {
            Some((
                codes::PLUGIN_TOO_LARGE,
                "the call's params are over 256 KiB".to_string(),
            ))
        } else {
            None
        };
        if let Some((code, message)) = refusal {
            log::info!("plugin.call {} {}: {message}", call.ns, call.method);
            return Err(call
                .id
                .map(|id| CoreEvent::PluginResult(plugin_error(call.ns, id, code, &message)))
                .into_iter()
                .collect());
        }
        if let Some(id) = call.id {
            self.plugin_waiting.push((call.ns.clone(), id));
        }
        let sent = Sent::PluginCall {
            ns: call.ns.clone(),
            id: call.id,
        };
        Ok(self.send(companion::methods::PLUGIN_CALL, call, sent))
    }

    /// `plugin.set_enabled` of `ns`, or `None` while not connected. Its
    /// answer comes back as [`CoreEvent::Plugins`], after
    /// [`CoreEvent::Error`] when it was refused.
    pub fn plugin_set_enabled(&mut self, ns: &str, enabled: bool) -> Option<Request> {
        if self.link != Link::Online {
            return None;
        }
        let params = PluginSetEnabledParams {
            ns: ns.to_string(),
            enabled,
        };
        let sent = Sent::PluginSetEnabled { ns: ns.to_string() };
        Some(self.send(companion::methods::PLUGIN_SET_ENABLED, params, sent))
    }

    /// Something came from the daemon other than a message given to
    /// [`incoming`](Core::incoming) (a terminal frame, a binary transfer's
    /// message): the link is alive.
    pub fn heard(&mut self) {
        self.last_heard = self.now;
        self.ping_sent = None;
    }

    /// The clock: `now` on the driver's monotonic clock, and whether the
    /// app is in the background. After [`PING_IDLE`] (or
    /// [`PING_IDLE_BACKGROUND`]) with nothing from the daemon, a `ping`
    /// to send; with no answer to one in its wait, [`Output::Close`]. Then
    /// the transfers' timeouts.
    pub fn tick(&mut self, now: Duration, background: bool) -> Vec<Output<CoreEvent>> {
        self.now = self.now.max(now);
        let mut out = self.keep_alive(background);
        let mut b = Vec::new();
        self.blobs.tick(self.now, &mut b);
        out.extend(b.into_iter().map(blob));
        out
    }

    fn keep_alive(&mut self, background: bool) -> Outs {
        let mut out = Vec::new();
        if self.link == Link::Offline {
            return out;
        }
        match self.ping_sent {
            Some(at) if self.now.saturating_sub(at) >= self.ping_wait => {
                log::info!(
                    "link: no answer to a ping in {} s; reconnecting",
                    self.ping_wait.as_secs()
                );
                self.ping_sent = None;
                out.push(Output::Close("no answer to a ping".to_string()));
            }
            Some(_) => {}
            None if self.link == Link::Online
                && self.now.saturating_sub(self.last_heard)
                    >= if background {
                        PING_IDLE_BACKGROUND
                    } else {
                        PING_IDLE
                    } =>
            {
                self.ping_sent = Some(self.now);
                self.ping_wait = PING_WAIT;
                let params = PingParams {
                    active: Some(!background),
                };
                out.push(Output::Send(self.send(methods::PING, params, Sent::Ping)));
            }
            None => {}
        }
        out
    }

    /// A `ping` now, timed at [`PING_WAIT_RESUME`], so a socket that died
    /// while the app slept is closed and made again at once: on coming
    /// back to the front, and on a refresh. `active` says whether the user
    /// is there.
    pub fn ping_now(&mut self, active: bool) -> Request {
        let request = self.send(
            methods::PING,
            PingParams {
                active: Some(active),
            },
            Sent::Ping,
        );
        self.ping_sent = Some(self.now);
        self.ping_wait = PING_WAIT_RESUME;
        request
    }

    /// The server's name, from the last `hello`; empty before one.
    pub fn server(&self) -> &str {
        &self.server
    }

    /// What the daemon offers, as last told.
    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }

    /// A message from the daemon.
    pub fn incoming(&mut self, message: Incoming) -> Routed<T> {
        // Anything from the daemon shows the link is alive.
        self.heard();
        match message {
            Incoming::Response(response) => {
                let Some(sent) = response.id.as_ref().and_then(|id| self.sent.remove(id)) else {
                    log::warn!("a response to no request of ours: {:?}", response.id);
                    return Routed::Handled(Vec::new());
                };
                let result = match response.error {
                    Some(error) => Err(error),
                    None => Ok(response.result.unwrap_or(Value::Null)),
                };
                match sent {
                    Sent::Session(tag) => Routed::Reply { tag, result },
                    Sent::Hello => Routed::Handled(self.hello_answered(result)),
                    // Its answer, as anything heard, ends the wait.
                    Sent::Ping => Routed::Handled(Vec::new()),
                    Sent::PluginCall { ns, id } => {
                        Routed::Handled(events(self.plugin_call_answered(ns, id, result)))
                    }
                    Sent::PluginSetEnabled { ns } => {
                        Routed::Handled(events(self.plugin_set_enabled_answered(&ns, result)))
                    }
                    sent => Routed::Handled(self.terminal_answered(sent, result)),
                }
            }
            Incoming::Notification(note) => match note.method.as_str() {
                companion::methods::SERVER_CAPABILITIES => {
                    match parse_or_log::<ServerCapabilities>(note) {
                        Some(c) => Routed::Handled(self.capabilities_changed(c)),
                        None => Routed::Handled(Vec::new()),
                    }
                }
                companion::methods::PLUGIN_RESULT => {
                    let Some(r) = parse_or_log::<PluginResult>(note) else {
                        return Routed::Handled(Vec::new());
                    };
                    let key = (r.ns.clone(), r.id);
                    match self.plugin_waiting.iter().position(|w| *w == key) {
                        Some(i) => {
                            self.plugin_waiting.remove(i);
                            Routed::Handled(vec![Output::Event(CoreEvent::PluginResult(r))])
                        }
                        None => {
                            log::warn!("plugin.result for no call of ours: {} {}", r.ns, r.id);
                            Routed::Handled(Vec::new())
                        }
                    }
                }
                companion::methods::PLUGIN_NOTIFY => Routed::Handled(
                    parse_or_log::<PluginNotify>(note)
                        .map(|n| Output::Event(CoreEvent::PluginNotify(n)))
                        .into_iter()
                        .collect(),
                ),
                methods::TERMINAL_CLOSED => {
                    if let Some(c) = parse_or_log::<common::TerminalClosedParams>(note) {
                        log::info!("terminal {} closed: {:?}", c.terminal_id, c.reason);
                        self.terminals.update(|b| ((), b.closed(c)));
                    }
                    Routed::Handled(Vec::new())
                }
                _ => Routed::Notification(note),
            },
            Incoming::Request(request) => {
                log::warn!("ignoring a request from the daemon: {}", request.method);
                Routed::Handled(Vec::new())
            }
        }
    }

    fn hello_answered(&mut self, result: Result<Value, ErrorObject>) -> Outs {
        let value = match result {
            Ok(value) => value,
            Err(error) => return vec![Output::Event(CoreEvent::HelloRefused(error))],
        };
        match serde_json::from_value::<HelloResult>(value) {
            Ok(hello) => {
                self.link = Link::Online;
                self.server = hello.server.clone();
                // What `[llm]` offers; an older daemon's is both.
                self.capabilities = Capabilities {
                    llm: hello.llm.clone().unwrap_or_else(LlmInfo::available),
                    terminal: hello.terminal,
                    blob: hello.blob.clone(),
                };
                // The plugins; an older daemon has none.
                self.plugins = hello.plugins.clone().unwrap_or_default();
                let blob_info = hello.blob.clone();
                let terminal = hello.terminal;
                let mut out = vec![Output::Event(CoreEvent::Hello(Box::new(hello)))];
                // Binary transfers, if offered: uploads waiting start.
                let mut b = Vec::new();
                self.blobs.hello(blob_info, self.now, &mut b);
                out.extend(b.into_iter().map(blob));
                // The terminal mode, if offered: what was open opens again
                // (plan 20261027_07, step 4).
                let acts = self.terminals.update(|b| b.set_info(terminal));
                self.acts(acts, &mut out);
                out.push(Output::Event(CoreEvent::Ready));
                out
            }
            Err(e) => vec![Output::Event(CoreEvent::HelloUnreadable(e.to_string()))],
        }
    }

    /// `server.capabilities`: the terminal mode first, then the event, then
    /// the binary transfers, in the order a client has always seen them.
    fn capabilities_changed(&mut self, c: ServerCapabilities) -> Outs {
        self.set_capabilities(&c);
        let mut out = Vec::new();
        // `terminal` is always sent while offered: none is none.
        let acts = self.terminals.update(|b| b.set_info(c.terminal));
        self.acts(acts, &mut out);
        let blob_info = c.blob.clone();
        out.push(Output::Event(CoreEvent::Capabilities(c)));
        if let Some(info) = blob_info {
            let mut b = Vec::new();
            self.blobs.capabilities(info, self.now, &mut b);
            out.extend(b.into_iter().map(blob));
        }
        out
    }

    /// `server.capabilities`: `terminal` is always sent while offered, so
    /// none is none; the rest only when they change.
    fn set_capabilities(&mut self, c: &ServerCapabilities) {
        self.capabilities.terminal = c.terminal;
        if let Some(llm) = &c.llm {
            self.capabilities.llm = llm.clone();
        }
        if let Some(blob) = &c.blob {
            self.capabilities.blob = Some(blob.clone());
        }
        if let Some(plugins) = &c.plugins {
            self.plugins = plugins.clone();
        }
    }

    // --- The link's other kinds -------------------------------------------

    /// A message of the link's binary kind (kind 2) came. One whose header
    /// cannot be read closes the connection (plan 20261028_05, decision
    /// 4.1).
    pub fn binary(&mut self, bytes: &[u8]) -> Vec<Output<CoreEvent>> {
        self.heard();
        let mut b = Vec::new();
        let read = self.blobs.on_binary(bytes, self.now, &mut b);
        let mut out: Outs = b.into_iter().map(blob).collect();
        if let Err(why) = read {
            log::warn!("closing the connection: {why}");
            out.push(Output::Close(why));
        }
        out
    }

    /// The writer wrote one of `transfer`'s CHUNKs: its progress, and the
    /// next CHUNK queued (at most two at a time).
    pub fn binary_written(&mut self, transfer: u32) -> Vec<Output<CoreEvent>> {
        let mut b = Vec::new();
        self.blobs.written(transfer, self.now, &mut b);
        b.into_iter().map(blob).collect()
    }

    /// The kind-2 messages to send, in order, each with `Some(transfer)`
    /// when it is a CHUNK for the writer's bulk queue. The driver takes
    /// them after carrying out each batch of outputs.
    pub fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)> {
        self.blobs.take()
    }

    /// A message of the link's terminal kind came: a frame, shown when it
    /// can be and then acknowledged. Bytes that are not a frame are logged
    /// and dropped.
    pub fn terminal_frame(&mut self, bytes: &[u8]) -> Vec<Output<CoreEvent>> {
        self.heard();
        let mut out = Vec::new();
        match libflankr_term::Frame::decode(bytes) {
            Ok(frame) => {
                let acts = self.terminals.update(|b| b.frame(frame));
                self.acts(acts, &mut out);
            }
            Err(e) => log::warn!("a terminal frame from the daemon does not decode: {e}"),
        }
        out
    }

    // --- Terminals ---------------------------------------------------------

    /// Runs `f` on the terminals' book and carries out what it asks for.
    fn on_terminals(
        &mut self,
        f: impl FnOnce(&mut crate::terminal::Book) -> (Vec<Act>, bool),
    ) -> Outs {
        let acts = self.terminals.update(f);
        let mut out = Vec::new();
        self.acts(acts, &mut out);
        out
    }

    /// Opens `session`'s terminal, at the app's fit if it gives one; it
    /// stays wanted, and opens again on each connection, until closed.
    pub fn terminal_open(
        &mut self,
        session: String,
        cols_hint: Option<u16>,
        rows_hint: Option<u16>,
    ) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.open(session, cols_hint, rows_hint))
    }

    /// Closes `session`'s terminal.
    pub fn terminal_close(&mut self, session: &str) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.close(session))
    }

    /// Closes every terminal (the app leaving the foreground).
    pub fn terminal_close_all(&mut self) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.close_all())
    }

    /// Arms `session`'s terminal for typing.
    pub fn terminal_arm(&mut self, session: &str) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.arm(session))
    }

    /// Types `keys` into `session`'s terminal, in batches, arming it first
    /// when it takes typing.
    pub fn terminal_keys(&mut self, session: &str, keys: &str) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.send_keys(session, keys))
    }

    /// Scrolls `session`'s terminal by `lines`, coalesced.
    pub fn terminal_scroll(&mut self, session: &str, lines: i32) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.scroll(session, lines))
    }

    /// The app's fit for `session`'s terminal.
    pub fn terminal_resize(
        &mut self,
        session: &str,
        cols: u16,
        rows: u16,
    ) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.resize(session, cols, rows))
    }

    /// A mouse event in `session`'s terminal, pane-local.
    pub fn terminal_mouse(
        &mut self,
        session: &str,
        kind: common::TerminalMouseKind,
        col: u16,
        row: u16,
        modifiers: u8,
    ) -> Vec<Output<CoreEvent>> {
        let e = MouseEvent {
            kind,
            col,
            row,
            modifiers,
        };
        self.on_terminals(|b| b.mouse(session, e))
    }

    /// A tap on a choice's `row` in `session`'s terminal.
    pub fn terminal_choice_tap(&mut self, session: &str, row: u16) -> Vec<Output<CoreEvent>> {
        self.on_terminals(|b| b.choice_tap(session, row))
    }

    /// `terminal.paste` of `text` or of the attached `images` into
    /// `session`'s armed terminal (plan 20261028_05, the 23:43 EDT
    /// amendment, item 2). Not armed, but taking typing, it is armed
    /// first, and once the arm is answered [`TerminalEvent::PasteArmed`]
    /// hands the paste back to the client (plan 20261103_01, decision 2). What cannot be pasted is said as [`TerminalEvent::Error`].
    pub fn terminal_paste(
        &mut self,
        session: &str,
        text: Option<String>,
        images: Vec<u8>,
    ) -> Vec<Output<CoreEvent>> {
        let mut out = Vec::new();
        let online = self.link == Link::Online;
        if online
            && self.terminals.armed_id(session).is_none()
            && self.terminals.status(session).is_some_and(|s| s.input)
        {
            let acts = self.terminals.update(|b| (b.arm_for_input(session), false));
            self.paste_after_arm = Some((session.to_string(), text, images));
            self.acts(acts, &mut out);
            return out;
        }
        let terminal_id = if !online {
            Err("I'm not connected to flankr.".to_string())
        } else {
            self.terminals
                .armed_id(session)
                .ok_or_else(|| "The terminal is not open for typing.".to_string())
        };
        let refs = if images.is_empty() {
            Ok(Vec::new())
        } else {
            self.blobs.references(&images, session)
        };
        let text = match text {
            Some(t) if t.len() > common::TERMINAL_PASTE_TEXT_MAX => Err(format!(
                "At most {} bytes can be pasted at once.",
                common::TERMINAL_PASTE_TEXT_MAX
            )),
            Some(t) if t.is_empty() => Err("Nothing to paste.".to_string()),
            t => Ok(t),
        };
        match (terminal_id, refs, text) {
            (Ok(terminal_id), Ok(images_refs), Ok(text)) => {
                let params = common::TerminalPasteParams {
                    terminal_id,
                    text,
                    images: images_refs,
                };
                let request = self.send(
                    methods::TERMINAL_PASTE,
                    params,
                    Sent::TerminalPaste { images },
                );
                out.push(Output::Send(request));
            }
            (Err(why), _, _) | (_, Err(why), _) | (_, _, Err(why)) => {
                out.push(Output::Event(CoreEvent::Terminal(TerminalEvent::Error(
                    why,
                ))));
            }
        }
        out
    }

    /// Carries out what the terminals asked for.
    fn acts(&mut self, acts: Vec<Act>, out: &mut Outs) {
        for act in acts {
            let (method, params, sent) = match act {
                Act::Open {
                    session,
                    cols_hint,
                    rows_hint,
                } => {
                    let params = common::TerminalOpenParams {
                        pane_id: session.clone(),
                        cols_hint,
                        rows_hint,
                        // libflankr_term 0.1.1 decodes the trailer.
                        cursor: true,
                        // And 0.1.2 the input rows (plan 20261103_01).
                        input_rows: true,
                    };
                    (
                        methods::TERMINAL_OPEN,
                        to_value(params),
                        Sent::TerminalOpen(session),
                    )
                }
                Act::Close { terminal_id } => (
                    methods::TERMINAL_CLOSE,
                    to_value(common::TerminalCloseParams { terminal_id }),
                    Sent::TerminalClose,
                ),
                Act::Ack { terminal_id, seq } => {
                    out.push(Output::Notify(Notification::new(
                        methods::TERMINAL_ACK,
                        common::TerminalAckParams { terminal_id, seq },
                    )));
                    continue;
                }
                Act::Arm {
                    session,
                    terminal_id,
                } => (
                    methods::TERMINAL_INPUT_ARM,
                    to_value(common::TerminalInputArmParams { terminal_id }),
                    Sent::TerminalArm(session),
                ),
                Act::Keys {
                    session,
                    terminal_id,
                    keys,
                } => (
                    methods::TERMINAL_INPUT,
                    to_value(common::TerminalInputParams { terminal_id, keys }),
                    Sent::TerminalInput(session),
                ),
                Act::Scroll {
                    session,
                    terminal_id,
                    lines,
                } => (
                    methods::TERMINAL_SCROLL,
                    to_value(common::TerminalScrollParams { terminal_id, lines }),
                    Sent::TerminalScroll(session),
                ),
                Act::Resize {
                    session,
                    terminal_id,
                    cols,
                    rows,
                } => (
                    methods::TERMINAL_RESIZE,
                    to_value(common::TerminalResizeParams {
                        terminal_id,
                        cols,
                        rows,
                    }),
                    Sent::TerminalResize(session),
                ),
                Act::Mouse {
                    session,
                    terminal_id,
                    event: e,
                } => (
                    methods::TERMINAL_MOUSE,
                    to_value(common::TerminalMouseParams {
                        terminal_id,
                        kind: e.kind,
                        col: e.col,
                        row: e.row,
                        modifiers: e.modifiers,
                    }),
                    Sent::TerminalMouse(session),
                ),
                Act::ChoiceTap {
                    session,
                    terminal_id,
                    row,
                } => (
                    methods::TERMINAL_CHOICE_TAP,
                    to_value(common::TerminalChoiceTapParams { terminal_id, row }),
                    Sent::TerminalChoiceTap(session),
                ),
                Act::Error(message) => {
                    out.push(Output::Event(CoreEvent::Terminal(TerminalEvent::Error(
                        message,
                    ))));
                    continue;
                }
            };
            out.push(Output::Send(self.send(method, params, sent)));
        }
    }

    /// The answer to a `terminal.*` request.
    fn terminal_answered(&mut self, sent: Sent<T>, result: Result<Value, ErrorObject>) -> Outs {
        let mut out = Vec::new();
        let no_method = |e: &ErrorObject| e.code == codes::METHOD_NOT_FOUND;
        let acts = match (sent, result) {
            (Sent::TerminalOpen(session), Err(error)) => {
                let message = line(&error);
                let no_method = no_method(&error);
                self.terminals
                    .update(|b| b.open_failed(&session, message, no_method))
            }
            (Sent::TerminalOpen(session), Ok(result)) => {
                match serde_json::from_value::<common::TerminalOpenResult>(result) {
                    Ok(r) => self.terminals.update(|b| b.opened(&session, r)),
                    Err(e) => self
                        .terminals
                        .update(|b| b.open_failed(&session, format!("a bad result: {e}"), false)),
                }
            }
            (Sent::TerminalClose, Err(error)) => {
                log::debug!("terminal.close: {}", line(&error));
                Vec::new()
            }
            (Sent::TerminalClose, Ok(_)) => Vec::new(),
            (Sent::TerminalPaste { .. }, Err(error)) => {
                let line = if no_method(&error) {
                    "This flankr can't paste into the terminal.".to_string()
                } else {
                    format!("terminal.paste: {}", line(&error))
                };
                out.push(Output::Event(CoreEvent::Terminal(TerminalEvent::Error(
                    line,
                ))));
                Vec::new()
            }
            (Sent::TerminalPaste { images }, Ok(_)) => {
                let mut b = Vec::new();
                self.blobs.used(&images, &mut b);
                out.extend(b.into_iter().map(blob));
                Vec::new()
            }
            (Sent::TerminalArm(session), Err(error)) => {
                self.paste_after_arm = None;
                let message = line(&error);
                self.terminals.update(|b| b.armed(&session, Err(message)))
            }
            (Sent::TerminalArm(session), Ok(result)) => {
                let secs = serde_json::from_value::<common::TerminalInputArmResult>(result)
                    .map(|r| r.expires_in_s)
                    .map_err(|e| format!("a bad result: {e}"));
                let ok = secs.is_ok();
                let acts = self.terminals.update(|b| b.armed(&session, secs));
                self.acts(acts, &mut out);
                // A paste that waited for the arm (plan 20261103_01,
                // decision 2): the client's to paste where it is now.
                if let Some((pane, text, images)) = self.paste_after_arm.take()
                    && ok
                    && pane == session
                {
                    out.push(Output::Event(CoreEvent::Terminal(
                        TerminalEvent::PasteArmed {
                            session: pane,
                            text,
                            images,
                        },
                    )));
                }
                Vec::new()
            }
            (Sent::TerminalChoiceTap(session), result) => {
                let r = match result {
                    Ok(result) => serde_json::from_value::<common::TerminalChoiceTapResult>(result)
                        .map(|r| format!("option {} ({})", r.option + 1, r.label))
                        .map_err(|e| format!("a bad result: {e}")),
                    Err(error) => Err(line(&error)),
                };
                self.terminals.update(|b| b.choice_tapped(&session, r))
            }
            (Sent::TerminalInput(session), result) => {
                let r = result.map(|_| ()).map_err(|e| line(&e));
                self.terminals.update(|b| b.keys_sent(&session, r))
            }
            (Sent::TerminalScroll(session), result) => {
                let r = match result {
                    Ok(result) => serde_json::from_value::<common::TerminalScrollResult>(result)
                        .map_err(|e| format!("a bad result: {e}")),
                    Err(error) => Err(line(&error)),
                };
                self.terminals.update(|b| b.scrolled(&session, r))
            }
            (Sent::TerminalResize(session), result) => {
                let no_method = result.as_ref().err().is_some_and(no_method);
                let r = result.map(|_| ()).map_err(|e| line(&e));
                self.terminals.update(|b| b.resized(&session, r, no_method))
            }
            (Sent::TerminalMouse(session), result) => {
                let r = result.map(|_| ()).map_err(|e| line(&e));
                self.terminals.update(|b| b.mouse_sent(&session, r))
            }
            // Routed before: never here.
            (
                Sent::Hello
                | Sent::Ping
                | Sent::PluginCall { .. }
                | Sent::PluginSetEnabled { .. }
                | Sent::Session(_),
                _,
            ) => Vec::new(),
        };
        self.acts(acts, &mut out);
        out
    }

    /// `plugin.call`'s answer: accepted, the plugin's answer follows as
    /// `plugin.result`; refused, a call with an `id` is answered here.
    fn plugin_call_answered(
        &mut self,
        ns: String,
        id: Option<u64>,
        result: Result<Value, ErrorObject>,
    ) -> Vec<CoreEvent> {
        let Err(error) = result else {
            return Vec::new();
        };
        log::info!("plugin.call {ns}: {} ({})", error.message, error.code);
        let Some(id) = id else {
            return Vec::new();
        };
        self.plugin_waiting.retain(|w| !(w.0 == ns && w.1 == id));
        vec![CoreEvent::PluginResult(PluginResult {
            ns,
            id,
            result: None,
            error: Some(error),
        })]
    }

    /// `plugin.set_enabled`'s answer: the list as written, or as it was
    /// with the refusal's line.
    fn plugin_set_enabled_answered(
        &mut self,
        ns: &str,
        result: Result<Value, ErrorObject>,
    ) -> Vec<CoreEvent> {
        let mut events = Vec::new();
        match result {
            Ok(value) => match serde_json::from_value::<PluginSetEnabledResult>(value) {
                Ok(r) => {
                    if let Some(p) = self.plugins.iter_mut().find(|p| p.ns == ns) {
                        p.enabled = r.enabled;
                    }
                }
                Err(e) => log::warn!("a bad plugin.set_enabled result: {e}"),
            },
            Err(error) => {
                log::warn!(
                    "plugin.set_enabled {ns}: {} ({})",
                    error.message,
                    error.code
                );
                events.push(CoreEvent::Error(error.message));
            }
        }
        events.push(CoreEvent::Plugins(self.plugins.clone()));
        events
    }
}

/// Events as outputs.
fn events(events: Vec<CoreEvent>) -> Outs {
    events.into_iter().map(Output::Event).collect()
}

/// An error as the companion has always said it: `message (code)`.
fn line(error: &ErrorObject) -> String {
    format!("{} ({})", error.message, error.code)
}

/// Params as JSON, as `Request::new` makes them.
fn to_value(params: impl serde::Serialize) -> Value {
    serde_json::to_value(params).unwrap_or(Value::Null)
}

/// A refused or cancelled plugin call's answer.
fn plugin_error(ns: String, id: u64, code: i64, message: &str) -> PluginResult {
    PluginResult {
        ns,
        id,
        result: None,
        error: Some(ErrorObject::new(code, message)),
    }
}

/// A notification's params, or `None`, logged, when they do not read.
fn parse_or_log<P: serde::de::DeserializeOwned>(note: Notification) -> Option<P> {
    match serde_json::from_value(note.params) {
        Ok(v) => Some(v),
        Err(e) => {
            log::warn!("a bad {} notification: {e}", note.method);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use libflankr_proto::Response;
    use serde_json::json;

    fn answer(request: &Request, result: Value) -> Incoming {
        Incoming::Response(Response::ok(request.id.clone(), result))
    }

    fn hello_result() -> Value {
        json!({
            "server": "flankr",
            "session_id": "companion:s23",
            "vocabulary": ["flankr"],
            "llm": {"general_agent": false, "summaries": true, "reason": "no key"},
            "terminal": {"input": true},
        })
    }

    #[test]
    fn hello_continues_the_session_and_keeps_what_the_daemon_offers() {
        let mut core: Core<u32> = Core::new("companion:test", Arc::default());
        core.connected(Duration::ZERO);
        let hello = core.hello_request(Some("companion:s23"));
        assert_eq!(hello.method, "hello");
        assert_eq!(hello.id, Id::Number(1));
        let params: HelloParams = serde_json::from_value(hello.params.clone()).unwrap();
        assert_eq!(params.client, "companion:test");
        assert_eq!(params.protocol, protocols::COMPANION);
        assert_eq!(params.version, companion::VERSION);
        assert_eq!(params.session_id.as_deref(), Some("companion:s23"));
        assert_eq!(core.capabilities(), &Capabilities::default());

        let Routed::Handled(events) = core.incoming(answer(&hello, hello_result())) else {
            panic!("hello is the connection's");
        };
        let [
            Output::Event(CoreEvent::Hello(result)),
            Output::Event(CoreEvent::Ready),
        ] = events.as_slice()
        else {
            panic!("{events:?}");
        };
        assert_eq!(result.session_id.as_deref(), Some("companion:s23"));
        assert_eq!(core.server(), "flankr");
        assert!(!core.capabilities().llm.general_agent);
        assert!(core.capabilities().terminal.is_some_and(|t| t.input));
        assert_eq!(core.capabilities().blob, None);
        // Answered once: a second answer is to no request.
        assert_eq!(
            core.incoming(answer(&hello, hello_result())),
            Routed::Handled(Vec::new())
        );
    }

    #[test]
    fn a_refused_or_unreadable_hello_is_said() {
        let mut core: Core<u32> = Core::new("c", Arc::default());
        let hello = core.hello_request(None);
        let error = ErrorObject::new(-32001, "not paired");
        let refused = Incoming::Response(Response::err(Some(hello.id.clone()), error.clone()));
        assert_eq!(
            core.incoming(refused),
            Routed::Handled(vec![Output::Event(CoreEvent::HelloRefused(error))])
        );
        let hello = core.hello_request(None);
        let Routed::Handled(events) = core.incoming(answer(&hello, json!(7))) else {
            panic!();
        };
        assert!(matches!(
            events.as_slice(),
            [Output::Event(CoreEvent::HelloUnreadable(_))]
        ));
        assert_eq!(core.server(), "");
    }

    #[test]
    fn replies_go_back_with_their_tags() {
        let mut core: Core<&str> = Core::new("c", Arc::default());
        let list = core.request("agents.list", json!({}), "list");
        let send = core.request("agents.send", json!({"text": "hi"}), "send");
        assert_eq!(
            (list.id.clone(), send.id.clone()),
            (Id::Number(1), Id::Number(2))
        );
        // In any order, each with its own tag; a result-less one as null.
        let error = ErrorObject::new(-32602, "bad");
        assert_eq!(
            core.incoming(Incoming::Response(Response::err(
                Some(send.id.clone()),
                error.clone()
            ))),
            Routed::Reply {
                tag: "send",
                result: Err(error),
            }
        );
        assert_eq!(
            core.incoming(answer(&list, json!({"agents": []}))),
            Routed::Reply {
                tag: "list",
                result: Ok(json!({"agents": []})),
            }
        );
        // A request forgotten, or from before the connection closed, is
        // answered to no request.
        let late = core.request("agents.list", json!({}), "late");
        assert_eq!(core.forget(&late.id), Some("late"));
        assert_eq!(
            core.incoming(answer(&late, json!({}))),
            Routed::Handled(Vec::new())
        );
        let old = core.request("agents.list", json!({}), "old");
        core.disconnected();
        core.connected(Duration::ZERO);
        assert_eq!(
            core.incoming(answer(&old, json!({}))),
            Routed::Handled(Vec::new())
        );
        // Ids keep counting across connections.
        assert_eq!(core.request("x", json!({}), "x").id, Id::Number(5));
    }

    #[test]
    fn capabilities_are_kept_and_other_notifications_passed_on() {
        let mut core: Core<()> = Core::new("c", Arc::default());
        let hello = core.hello_request(None);
        core.incoming(answer(&hello, hello_result()));
        let note = Notification::new(
            companion::methods::SERVER_CAPABILITIES,
            json!({"llm": {"general_agent": true, "summaries": true}}),
        );
        let Routed::Handled(events) = core.incoming(Incoming::Notification(note)) else {
            panic!();
        };
        assert!(matches!(
            events.as_slice(),
            [Output::Event(CoreEvent::Capabilities(_))]
        ));
        assert!(core.capabilities().llm.general_agent);
        // `terminal` is always sent while offered: none is none.
        assert_eq!(core.capabilities().terminal, None);
        let other = Notification::new("turn.say", json!({"turn_id": 1}));
        assert_eq!(
            core.incoming(Incoming::Notification(other.clone())),
            Routed::Notification(other)
        );
        // A probe's hello is not awaited here.
        let probe = core.probe_hello_request();
        assert_eq!(probe.id, Id::Number(1));
        let params: HelloParams = serde_json::from_value(probe.params).unwrap();
        assert_eq!(params.session_id, None);
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    /// Online at `at`, with hello answered.
    fn online_at(at: Duration) -> Core<()> {
        let mut core = Core::new("c", Arc::default());
        core.tick(at, false);
        core.connected(at);
        let hello = core.hello_request(None);
        core.incoming(answer(&hello, hello_result()));
        core
    }

    fn pings(out: &[Output<CoreEvent>]) -> Vec<Option<bool>> {
        out.iter()
            .filter_map(|o| match o {
                Output::Send(r) if r.method == "ping" => {
                    let p: PingParams = serde_json::from_value(r.params.clone()).unwrap();
                    Some(p.active)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_quiet_link_is_pinged_and_closed_when_the_ping_goes_unanswered() {
        let mut core = online_at(secs(100));
        assert!(core.tick(secs(129), false).is_empty());
        let out = core.tick(secs(130), false);
        assert_eq!(pings(&out), [Some(true)]);
        // One at a time; unanswered for PING_WAIT, the link is closed.
        assert!(core.tick(secs(139), false).is_empty());
        assert_eq!(
            core.tick(secs(140), false),
            [Output::Close("no answer to a ping".to_string())]
        );
    }

    #[test]
    fn anything_heard_puts_off_the_ping_and_answers_one() {
        let mut core = online_at(secs(0));
        core.tick(secs(20), false);
        core.heard();
        assert!(core.tick(secs(49), false).is_empty());
        let out = core.tick(secs(50), false);
        let Output::Send(ping) = &out[0] else {
            panic!("{out:?}");
        };
        // Its answer is the connection's own, and ends the wait.
        assert_eq!(
            core.incoming(answer(ping, json!({}))),
            Routed::Handled(Vec::new())
        );
        assert!(core.tick(secs(79), false).is_empty());
        assert_eq!(pings(&core.tick(secs(80), false)), [Some(true)]);
    }

    #[test]
    fn the_background_pings_rarely_and_a_resume_ping_is_timed_short() {
        let mut core = online_at(secs(0));
        assert!(core.tick(secs(269), true).is_empty());
        assert_eq!(pings(&core.tick(secs(270), true)), [Some(false)]);
        // Answered; back in front, a ping now with PING_WAIT_RESUME.
        core.heard();
        let resume = core.ping_now(true);
        assert_eq!(resume.method, "ping");
        assert!(core.tick(secs(272), false).is_empty());
        assert_eq!(
            core.tick(secs(273), false),
            [Output::Close("no answer to a ping".to_string())]
        );
    }

    #[test]
    fn no_ping_while_offline_or_greeting() {
        let mut core: Core<()> = Core::new("c", Arc::default());
        assert!(core.tick(secs(1000), false).is_empty());
        core.connected(secs(1000));
        core.hello_request(None);
        assert!(core.tick(secs(2000), false).is_empty());
        let mut core = online_at(secs(0));
        core.disconnected();
        assert!(core.tick(secs(1000), false).is_empty());
    }

    const PLANNING: &str = "dev.flankr.plugins.planning";

    fn call(id: Option<u64>, method: &str) -> PluginCall {
        PluginCall {
            ns: PLANNING.into(),
            id,
            method: method.into(),
            params: json!({"plan": "x"}),
            session: Some("w1:p1".into()),
        }
    }

    /// Online, with the planning plugin listed, disabled.
    fn with_plugins() -> Core<()> {
        let mut core: Core<()> = Core::new("c", Arc::default());
        core.connected(Duration::ZERO);
        let hello = core.hello_request(None);
        let mut result = hello_result();
        result["plugins"] = json!([{"ns": PLANNING, "name": "Planning", "enabled": false}]);
        core.incoming(answer(&hello, result));
        core
    }

    fn plugin_result(id: u64) -> Notification {
        Notification::new(
            companion::methods::PLUGIN_RESULT,
            json!({"ns": PLANNING, "id": id, "result": {"ok": true}}),
        )
    }

    #[test]
    fn a_plugin_call_is_sent_and_its_result_routed_by_ns_and_id() {
        let mut core = with_plugins();
        assert_eq!(core.plugins()[0].ns, PLANNING);
        let request = core.plugin_call(call(Some(7), "plans.list")).unwrap();
        assert_eq!(request.method, "plugin.call");
        assert_eq!(request.params["session"], "w1:p1");
        // Accepted: nothing yet; the plugin's answer follows.
        assert_eq!(
            core.incoming(answer(&request, json!({}))),
            Routed::Handled(Vec::new())
        );
        let Routed::Handled(events) = core.incoming(Incoming::Notification(plugin_result(7)))
        else {
            panic!();
        };
        assert!(
            matches!(events.as_slice(), [Output::Event(CoreEvent::PluginResult(r))] if r.id == 7 && r.error.is_none())
        );
        // Answered once: a second is for no call of ours.
        assert_eq!(
            core.incoming(Incoming::Notification(plugin_result(7))),
            Routed::Handled(Vec::new())
        );
        // A notification passes through.
        let notify = Notification::new(
            companion::methods::PLUGIN_NOTIFY,
            json!({"ns": PLANNING, "method": "progress", "params": {}}),
        );
        let Routed::Handled(events) = core.incoming(Incoming::Notification(notify)) else {
            panic!();
        };
        assert!(
            matches!(events.as_slice(), [Output::Event(CoreEvent::PluginNotify(n))] if n.method == "progress")
        );
    }

    #[test]
    fn a_plugin_call_refused_here_or_by_the_daemon_is_answered() {
        let mut core = with_plugins();
        // Malformed: refused at once, answered when it has an id.
        let Err(events) = core.plugin_call(call(Some(1), "Not A Method")) else {
            panic!();
        };
        assert!(matches!(events.as_slice(),
            [CoreEvent::PluginResult(r)] if r.error.as_ref().unwrap().code == codes::INVALID_PARAMS));
        assert_eq!(
            core.plugin_call(call(None, "Not A Method")),
            Err(Vec::new())
        );
        // The daemon refuses one.
        let request = core.plugin_call(call(Some(2), "plans.list")).unwrap();
        let error = ErrorObject::new(-32030, "disabled");
        let refused = Incoming::Response(Response::err(Some(request.id.clone()), error.clone()));
        assert_eq!(
            core.incoming(refused),
            Routed::Handled(vec![Output::Event(CoreEvent::PluginResult(PluginResult {
                ns: PLANNING.into(),
                id: 2,
                result: None,
                error: Some(error),
            }))])
        );
        // One waiting when the connection closes is cancelled.
        core.plugin_call(call(Some(3), "plans.list")).unwrap();
        let events = core.disconnected();
        assert!(matches!(events.as_slice(),
            [Output::Event(CoreEvent::PluginResult(r))] if r.id == 3 && r.error.as_ref().unwrap().code == codes::CANCELLED));
        // Offline: refused at once.
        let Err(events) = core.plugin_call(call(Some(4), "plans.list")) else {
            panic!();
        };
        assert!(matches!(events.as_slice(),
            [CoreEvent::PluginResult(r)] if r.error.as_ref().unwrap().code == codes::UNAVAILABLE));
        assert_eq!(core.plugin_set_enabled(PLANNING, true), None);
    }

    #[test]
    fn a_plugin_toggle_gives_the_list_written_or_as_it_was() {
        let mut core = with_plugins();
        let on = core.plugin_set_enabled(PLANNING, true).unwrap();
        assert_eq!(on.params, json!({"ns": PLANNING, "enabled": true}));
        let Routed::Handled(events) = core.incoming(answer(&on, json!({"enabled": true}))) else {
            panic!();
        };
        assert!(
            matches!(events.as_slice(), [Output::Event(CoreEvent::Plugins(p))] if p[0].enabled)
        );
        assert!(core.plugins()[0].enabled);
        let off = core.plugin_set_enabled(PLANNING, false).unwrap();
        let refused = Incoming::Response(Response::err(
            Some(off.id.clone()),
            ErrorObject::new(-1, "no"),
        ));
        let Routed::Handled(events) = core.incoming(refused) else {
            panic!();
        };
        assert!(matches!(events.as_slice(),
            [Output::Event(CoreEvent::Error(e)), Output::Event(CoreEvent::Plugins(p))] if e == "no" && p[0].enabled));
    }

    #[test]
    fn a_wanted_terminal_opens_on_hello_and_its_answers_stay_here() {
        let terminals: Arc<Terminals> = Arc::default();
        let mut core: Core<()> = Core::new("c", terminals.clone());
        // Wanted offline: it waits for a daemon that offers the mode.
        assert!(
            core.terminal_open("w1:p1".into(), Some(80), Some(24))
                .is_empty()
        );
        assert!(terminals.status("w1:p1").is_some_and(|t| t.opening));
        core.connected(Duration::ZERO);
        let hello = core.hello_request(None);
        let Routed::Handled(out) = core.incoming(answer(&hello, hello_result())) else {
            panic!();
        };
        // The hello, then `terminal.open`, then the client's turn.
        let [
            Output::Event(CoreEvent::Hello(_)),
            Output::Send(open),
            Output::Event(CoreEvent::Ready),
        ] = out.as_slice()
        else {
            panic!("{out:?}");
        };
        assert_eq!(open.method, methods::TERMINAL_OPEN);
        assert_eq!(open.params["pane_id"], "w1:p1");
        let opened = json!({"terminal_id": 4, "cols": 80, "rows": 24});
        assert_eq!(
            core.incoming(answer(open, opened)),
            Routed::Handled(Vec::new())
        );
        assert!(terminals.status("w1:p1").is_some_and(|t| t.open));
        // Pasting into a terminal not armed arms it first.
        let out = core.terminal_paste("w1:p1", Some("ls".into()), Vec::new());
        let [Output::Send(arm)] = out.as_slice() else {
            panic!("{out:?}");
        };
        assert_eq!(arm.method, methods::TERMINAL_INPUT_ARM);
        let Routed::Handled(out) = core.incoming(answer(arm, json!({"expires_in_s": 60}))) else {
            panic!();
        };
        // The paste comes back to the client, to paste where it is now.
        assert_eq!(
            out,
            [Output::Event(CoreEvent::Terminal(
                TerminalEvent::PasteArmed {
                    session: "w1:p1".into(),
                    text: Some("ls".into()),
                    images: Vec::new(),
                }
            ))]
        );
        let out = core.terminal_paste("w1:p1", Some("ls".into()), Vec::new());
        let [Output::Send(paste)] = out.as_slice() else {
            panic!("{out:?}");
        };
        assert_eq!(paste.method, methods::TERMINAL_PASTE);
        assert_eq!(paste.params["text"], "ls");
        // Closing the connection leaves it wanted, to open again.
        assert!(core.disconnected().is_empty());
        assert!(terminals.status("w1:p1").is_some_and(|t| t.opening));
        let out = core.terminal_paste("w1:p1", Some("ls".into()), Vec::new());
        assert_eq!(
            out,
            [Output::Event(CoreEvent::Terminal(TerminalEvent::Error(
                "I'm not connected to flankr.".into()
            )))]
        );
    }

    #[test]
    fn a_paste_waiting_for_its_arm_goes_back_to_the_client_or_is_dropped() {
        let terminals: Arc<Terminals> = Arc::default();
        let mut core: Core<()> = Core::new("c", terminals.clone());
        core.terminal_open("w1:p1".into(), None, None);
        core.connected(Duration::ZERO);
        let hello = core.hello_request(None);
        let Routed::Handled(out) = core.incoming(answer(&hello, hello_result())) else {
            panic!();
        };
        let Some(Output::Send(open)) = out.iter().find(|o| matches!(o, Output::Send(_))) else {
            panic!("{out:?}");
        };
        let opened = json!({"terminal_id": 4, "cols": 80, "rows": 24});
        core.incoming(answer(open, opened));
        // A refused arm drops the paste: nothing is handed back.
        let out = core.terminal_paste("w1:p1", Some("ls".into()), Vec::new());
        let [Output::Send(arm)] = out.as_slice() else {
            panic!("{out:?}");
        };
        let refused = Incoming::Response(Response::err(
            Some(arm.id.clone()),
            ErrorObject::new(-1, "no"),
        ));
        let Routed::Handled(out) = core.incoming(refused) else {
            panic!();
        };
        assert!(
            !out.iter().any(|o| matches!(
                o,
                Output::Send(_)
                    | Output::Event(CoreEvent::Terminal(TerminalEvent::PasteArmed { .. }))
            )),
            "{out:?}"
        );
        // Armed: `Core` sends no paste itself. The client is handed it, to
        // paste into the session it shows by then, or to say there is none.
        let out = core.terminal_paste("w1:p1", None, vec![1]);
        let [Output::Send(arm)] = out.as_slice() else {
            panic!("{out:?}");
        };
        let Routed::Handled(out) = core.incoming(answer(arm, json!({"expires_in_s": 60}))) else {
            panic!();
        };
        assert!(!out.iter().any(|o| matches!(o, Output::Send(_))), "{out:?}");
        assert_eq!(
            out.last(),
            Some(&Output::Event(CoreEvent::Terminal(
                TerminalEvent::PasteArmed {
                    session: "w1:p1".into(),
                    text: None,
                    images: vec![1],
                }
            )))
        );
    }
}
