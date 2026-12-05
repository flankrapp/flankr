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
//! Terminals and binary transfers come here in later rounds of the plan's
//! step 6.

use std::collections::HashMap;
use std::time::Duration;

use libflankr_proto::common::{PingParams, methods, protocols};
use libflankr_proto::companion::{
    self, HelloParams, HelloResult, LlmInfo, PluginCall, PluginInfo, PluginNotify, PluginResult,
    PluginSetEnabledParams, PluginSetEnabledResult, ServerCapabilities,
};
use libflankr_proto::envelope::codes;
use libflankr_proto::{ErrorObject, Id, Incoming, Notification, Request};
use serde_json::Value;

use crate::Output;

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
    Session(T),
}

/// What [`Core::incoming`] made of a message.
#[derive(Debug, PartialEq)]
pub enum Routed<T> {
    /// Handled here; these are for the client.
    Handled(Vec<CoreEvent>),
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
    Hello(Box<HelloResult>),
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
}

impl<T> Core<T> {
    /// A client that calls itself `client` in `hello`.
    pub fn new(client: impl Into<String>) -> Self {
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
        }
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
        self.now = self.now.max(now);
        self.last_heard = self.now;
        self.ping_sent = None;
    }

    /// The connection closed: nothing is awaited, and nothing is pinged.
    /// Plugin calls waiting for their answer get none: they are cancelled,
    /// so the device half is not left waiting.
    pub fn disconnected(&mut self) -> Vec<CoreEvent> {
        self.link = Link::Offline;
        self.sent.clear();
        std::mem::take(&mut self.plugin_waiting)
            .into_iter()
            .map(|(ns, id)| {
                CoreEvent::PluginResult(plugin_error(
                    ns,
                    id,
                    codes::CANCELLED,
                    "the connection closed",
                ))
            })
            .collect()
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
    /// to send; with no answer to one in its wait, [`Output::Close`].
    pub fn tick<E>(&mut self, now: Duration, background: bool) -> Vec<Output<E>> {
        self.now = self.now.max(now);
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
                    Sent::Hello => Routed::Handled(vec![self.hello_answered(result)]),
                    // Its answer, as anything heard, ends the wait.
                    Sent::Ping => Routed::Handled(Vec::new()),
                    Sent::PluginCall { ns, id } => {
                        Routed::Handled(self.plugin_call_answered(ns, id, result))
                    }
                    Sent::PluginSetEnabled { ns } => {
                        Routed::Handled(self.plugin_set_enabled_answered(&ns, result))
                    }
                }
            }
            Incoming::Notification(note) => match note.method.as_str() {
                companion::methods::SERVER_CAPABILITIES => {
                    match parse_or_log::<ServerCapabilities>(note) {
                        Some(c) => {
                            self.set_capabilities(&c);
                            Routed::Handled(vec![CoreEvent::Capabilities(c)])
                        }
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
                            Routed::Handled(vec![CoreEvent::PluginResult(r)])
                        }
                        None => {
                            log::warn!("plugin.result for no call of ours: {} {}", r.ns, r.id);
                            Routed::Handled(Vec::new())
                        }
                    }
                }
                companion::methods::PLUGIN_NOTIFY => Routed::Handled(
                    parse_or_log::<PluginNotify>(note)
                        .map(CoreEvent::PluginNotify)
                        .into_iter()
                        .collect(),
                ),
                _ => Routed::Notification(note),
            },
            Incoming::Request(request) => {
                log::warn!("ignoring a request from the daemon: {}", request.method);
                Routed::Handled(Vec::new())
            }
        }
    }

    fn hello_answered(&mut self, result: Result<Value, ErrorObject>) -> CoreEvent {
        let value = match result {
            Ok(value) => value,
            Err(error) => return CoreEvent::HelloRefused(error),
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
                CoreEvent::Hello(Box::new(hello))
            }
            Err(e) => CoreEvent::HelloUnreadable(e.to_string()),
        }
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
        let mut core: Core<u32> = Core::new("companion:test");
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
        let [CoreEvent::Hello(result)] = events.as_slice() else {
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
        let mut core: Core<u32> = Core::new("c");
        let hello = core.hello_request(None);
        let error = ErrorObject::new(-32001, "not paired");
        let refused = Incoming::Response(Response::err(Some(hello.id.clone()), error.clone()));
        assert_eq!(
            core.incoming(refused),
            Routed::Handled(vec![CoreEvent::HelloRefused(error)])
        );
        let hello = core.hello_request(None);
        let Routed::Handled(events) = core.incoming(answer(&hello, json!(7))) else {
            panic!();
        };
        assert!(matches!(events.as_slice(), [CoreEvent::HelloUnreadable(_)]));
        assert_eq!(core.server(), "");
    }

    #[test]
    fn replies_go_back_with_their_tags() {
        let mut core: Core<&str> = Core::new("c");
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
        let mut core: Core<()> = Core::new("c");
        let hello = core.hello_request(None);
        core.incoming(answer(&hello, hello_result()));
        let note = Notification::new(
            companion::methods::SERVER_CAPABILITIES,
            json!({"llm": {"general_agent": true, "summaries": true}}),
        );
        let Routed::Handled(events) = core.incoming(Incoming::Notification(note)) else {
            panic!();
        };
        assert!(matches!(events.as_slice(), [CoreEvent::Capabilities(_)]));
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
        let mut core = Core::new("c");
        core.tick::<()>(at, false);
        core.connected(at);
        let hello = core.hello_request(None);
        core.incoming(answer(&hello, hello_result()));
        core
    }

    fn pings(out: &[Output<()>]) -> Vec<Option<bool>> {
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
        assert!(core.tick::<()>(secs(129), false).is_empty());
        let out = core.tick(secs(130), false);
        assert_eq!(pings(&out), [Some(true)]);
        // One at a time; unanswered for PING_WAIT, the link is closed.
        assert!(core.tick::<()>(secs(139), false).is_empty());
        assert_eq!(
            core.tick::<()>(secs(140), false),
            [Output::Close("no answer to a ping".to_string())]
        );
    }

    #[test]
    fn anything_heard_puts_off_the_ping_and_answers_one() {
        let mut core = online_at(secs(0));
        core.tick::<()>(secs(20), false);
        core.heard();
        assert!(core.tick::<()>(secs(49), false).is_empty());
        let out = core.tick::<()>(secs(50), false);
        let Output::Send(ping) = &out[0] else {
            panic!("{out:?}");
        };
        // Its answer is the connection's own, and ends the wait.
        assert_eq!(
            core.incoming(answer(ping, json!({}))),
            Routed::Handled(Vec::new())
        );
        assert!(core.tick::<()>(secs(79), false).is_empty());
        assert_eq!(pings(&core.tick(secs(80), false)), [Some(true)]);
    }

    #[test]
    fn the_background_pings_rarely_and_a_resume_ping_is_timed_short() {
        let mut core = online_at(secs(0));
        assert!(core.tick::<()>(secs(269), true).is_empty());
        assert_eq!(pings(&core.tick(secs(270), true)), [Some(false)]);
        // Answered; back in front, a ping now with PING_WAIT_RESUME.
        core.heard();
        let resume = core.ping_now(true);
        assert_eq!(resume.method, "ping");
        assert!(core.tick::<()>(secs(272), false).is_empty());
        assert_eq!(
            core.tick::<()>(secs(273), false),
            [Output::Close("no answer to a ping".to_string())]
        );
    }

    #[test]
    fn no_ping_while_offline_or_greeting() {
        let mut core: Core<()> = Core::new("c");
        assert!(core.tick::<()>(secs(1000), false).is_empty());
        core.connected(secs(1000));
        core.hello_request(None);
        assert!(core.tick::<()>(secs(2000), false).is_empty());
        let mut core = online_at(secs(0));
        core.disconnected();
        assert!(core.tick::<()>(secs(1000), false).is_empty());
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
        let mut core: Core<()> = Core::new("c");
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
            matches!(events.as_slice(), [CoreEvent::PluginResult(r)] if r.id == 7 && r.error.is_none())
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
            matches!(events.as_slice(), [CoreEvent::PluginNotify(n)] if n.method == "progress")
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
            Routed::Handled(vec![CoreEvent::PluginResult(PluginResult {
                ns: PLANNING.into(),
                id: 2,
                result: None,
                error: Some(error),
            })])
        );
        // One waiting when the connection closes is cancelled.
        core.plugin_call(call(Some(3), "plans.list")).unwrap();
        let events = core.disconnected();
        assert!(matches!(events.as_slice(),
            [CoreEvent::PluginResult(r)] if r.id == 3 && r.error.as_ref().unwrap().code == codes::CANCELLED));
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
        assert!(matches!(events.as_slice(), [CoreEvent::Plugins(p)] if p[0].enabled));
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
            [CoreEvent::Error(e), CoreEvent::Plugins(p)] if e == "no" && p[0].enabled));
    }
}
