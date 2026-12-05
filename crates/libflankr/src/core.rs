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
//! Plugin calls, terminals and binary transfers come here in later rounds
//! of the plan's step 6.

use std::collections::HashMap;
use std::time::Duration;

use libflankr_proto::common::{PingParams, methods, protocols};
use libflankr_proto::companion::{self, HelloParams, HelloResult, LlmInfo, ServerCapabilities};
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
    /// [`Core::capabilities`].
    Capabilities(ServerCapabilities),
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
            Sent::Hello | Sent::Ping => None,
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
    pub fn disconnected(&mut self) {
        self.link = Link::Offline;
        self.sent.clear();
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
                }
            }
            Incoming::Notification(note) => match note.method.as_str() {
                companion::methods::SERVER_CAPABILITIES => {
                    match serde_json::from_value::<ServerCapabilities>(note.params) {
                        Ok(c) => {
                            self.set_capabilities(&c);
                            Routed::Handled(vec![CoreEvent::Capabilities(c)])
                        }
                        Err(e) => {
                            log::warn!("a bad {} notification: {e}", note.method);
                            Routed::Handled(Vec::new())
                        }
                    }
                }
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
}
