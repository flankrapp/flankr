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
//! Pings, plugin calls, terminals and binary transfers come here in later
//! rounds of the plan's step 6.

use std::collections::HashMap;

use libflankr_proto::common::methods;
use libflankr_proto::common::protocols;
use libflankr_proto::companion::{self, HelloParams, HelloResult, LlmInfo, ServerCapabilities};
use libflankr_proto::{ErrorObject, Id, Incoming, Notification, Request};
use serde_json::Value;

/// What a request was sent for: the connection's own, or the client's,
/// with its tag.
#[derive(Debug)]
enum Sent<T> {
    Hello,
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
            Sent::Hello => None,
        }
    }

    /// A connection was made: nothing of the last one's is awaited.
    pub fn connected(&mut self) {
        self.sent.clear();
    }

    /// The connection closed: nothing is awaited.
    pub fn disconnected(&mut self) {
        self.sent.clear();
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
        core.connected();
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
        core.connected();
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
}
