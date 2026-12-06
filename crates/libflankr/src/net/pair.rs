//! The connections beside the links, each a sub-machine of [`Net`] on its
//! own [`RemoteKey::Attempt`]: pairing (the pairing request over `NK`, or
//! the device-code fallback's probe), the address check of a remote
//! already listed, and the revoke probe that asks a remote not in use to
//! forget this phone. Their timeouts are kept with [`NetOut::WakeAt`].

use std::sync::Arc;
use std::time::Duration;

use libflankr_proto::common::{self, methods};
use libflankr_proto::link::{
    self, DeviceCode, OFFER_LEN, PairAck, PairRefusal, PairResult, StaticKey,
};
use libflankr_proto::{Id, Incoming, Request, Response};
use libhardline::{Connection, Event as LinkEvent, LinkError, Output as LinkOutput, PairRequest};

use super::{
    DeviceCodeFallback, FLANKR_PROFILE, HANDSHAKE_TIMEOUT, KIND_JSON, LinkKey, Net, NetEvent,
    NetOut, RemoteKey, Session,
};
use crate::core::Core;
use crate::keys::{MAX_REMOTES, RemoteId, ServerRecord};
use crate::scan::{self, Pairing};

/// In the device-code fallback, how often to try again while the server
/// drops the connection (it does until the code is added).
pub const PAIRING_RETRY: Duration = Duration::from_secs(2);
/// How long a pairing tries at [`PAIRING_RETRY`] before it gives up.
pub const PAIRING_WINDOW: Duration = Duration::from_secs(10 * 60);
/// How long asking a remote that is not active to forget this phone may
/// take in all (plan 20261028_01, decision 22).
pub const REVOKE_TIMEOUT: Duration = Duration::from_secs(15);
/// How long checking a listed remote's new addresses from a link may take
/// in all.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// How long past the offer's time left a held pairing request waits for
/// the daemon's answer before giving up.
pub const RESULT_GRACE: Duration = Duration::from_secs(10);
/// How long the revoke probe waits for the answer to `link.unpair`, as the
/// session waits for it over a link.
const UNPAIR_WAIT: Duration = Duration::from_secs(5);

/// What a connection beside the links is told by the driver.
pub(super) enum AttemptIn {
    Dialed(Result<(), String>),
    Bytes(Vec<u8>),
    Closed,
}

/// An `IK` connection with this phone's key for a remote that says
/// `hello` in its handshake and reads the answers: the probe, the check
/// and the revoke. Each address has [`HANDSHAKE_TIMEOUT`] to connect and
/// make the handshake; then each answer waited for has its own time.
pub(super) struct Hello {
    conn: Box<Connection>,
    address: String,
    deadline: Duration,
    open: bool,
}

/// What a [`Hello`] came to.
enum HelloEvent {
    Answer(Response),
    Ended,
}

impl Hello {
    fn start(
        key: Arc<dyn StaticKey>,
        server_key: &[u8; 32],
        addresses: &[String],
        hello: &[u8],
    ) -> Result<Hello, LinkError> {
        let conn = Connection::dial(&FLANKR_PROFILE, key, server_key, addresses, Some(hello))?;
        Ok(Hello {
            conn: Box::new(conn),
            address: String::new(),
            deadline: Duration::MAX,
            open: false,
        })
    }

    /// Carries out what the connection asks, until it comes to something.
    fn pump<S: Session>(
        &mut self,
        remote: RemoteKey,
        now: Duration,
        out: &mut Vec<NetOut<S>>,
    ) -> Option<HelloEvent> {
        while let Some(output) = self.conn.poll_output() {
            match output {
                LinkOutput::Transmit(bytes) => out.push(NetOut::Write {
                    remote,
                    bytes,
                    transfer: None,
                }),
                LinkOutput::Dial(to) => {
                    self.address.clone_from(&to);
                    self.deadline = now + HANDSHAKE_TIMEOUT;
                    out.push(NetOut::Dial {
                        remote,
                        to: super::Dial::Tcp(to),
                    });
                }
                LinkOutput::Event(LinkEvent::Ready { .. }) => {
                    self.open = true;
                    self.deadline = now + HANDSHAKE_TIMEOUT;
                }
                LinkOutput::Event(LinkEvent::Message { protocol, bytes })
                    if protocol == u16::from(KIND_JSON) =>
                {
                    if let Ok(Incoming::Response(r)) = serde_json::from_slice::<Incoming>(&bytes) {
                        return Some(HelloEvent::Answer(r));
                    }
                }
                LinkOutput::Event(LinkEvent::Closed(reason)) => {
                    log::debug!("probe: {reason}");
                    return Some(HelloEvent::Ended);
                }
                _ => {}
            }
        }
        None
    }

    fn handle(&mut self, input: AttemptIn) {
        match input {
            AttemptIn::Dialed(Ok(())) => self.conn.handle_dialed(&self.address, Ok(())),
            AttemptIn::Dialed(Err(e)) => {
                log::debug!("probe: {}: {e}", self.address);
                self.conn
                    .handle_dialed(&self.address, Err(std::io::ErrorKind::Other));
            }
            AttemptIn::Bytes(bytes) => {
                let _ = self.conn.handle_input(&bytes);
            }
            AttemptIn::Closed => self.conn.handle_eof(),
        }
    }

    /// At its deadline: a dial or handshake moves on to the next address;
    /// whether an answer waited for is late.
    fn late(&mut self, now: Duration) -> bool {
        if now < self.deadline {
            return false;
        }
        if self.open {
            return true;
        }
        log::debug!("probe: {}: timed out", self.address);
        self.deadline = Duration::MAX;
        self.conn
            .handle_dialed(&self.address, Err(std::io::ErrorKind::TimedOut));
        false
    }

    fn next(&self) -> Duration {
        self.deadline
    }
}

/// A pairing in progress beside the open connection (decision 10): a
/// pairing request while it is sent and held, or the device-code fallback's
/// probe (the 14:37 EDT amendment).
pub(super) struct Probe {
    token: u64,
    /// The remote it pairs: a new record, or the listed one whose key was
    /// missing.
    record: ServerRecord,
    /// Whether the record is already in the list.
    listed: bool,
    /// The phone's new key for the remote, stored as `record.key_name` and
    /// deleted unless the pairing ends with the remote added.
    key: Arc<dyn StaticKey>,
    /// The link's offer; `None` for a version 2 link.
    offer: Option<[u8; OFFER_LEN]>,
    /// The [`NetEvent::PairingWords`] it gave, given again for the same
    /// link; `None` while the request is on its way.
    shown: Option<NetEvent>,
    stage: Stage,
}

enum Stage {
    /// Not yet sent.
    Starting,
    /// The pairing request over `NK`.
    Request {
        req: Box<PairRequest>,
        address: String,
        /// The address's time to connect and be answered, then, once the
        /// daemon holds it, the time for the owner's answer.
        deadline: Duration,
        /// A TCP connection to one of the addresses was opened.
        opened: bool,
        /// The daemon holds it.
        asked: bool,
    },
    /// The device-code fallback's probe: `IK` with `hello` every
    /// [`PAIRING_RETRY`] until `until`.
    Fallback {
        hello: Option<Hello>,
        until: Duration,
        retry_at: Duration,
    },
}

impl Probe {
    fn next(&self) -> Option<Duration> {
        match &self.stage {
            Stage::Starting => None,
            Stage::Request { deadline, .. } => Some(*deadline),
            Stage::Fallback { hello: Some(h), .. } => Some(h.next()),
            Stage::Fallback { retry_at, .. } => Some(*retry_at),
        }
    }

    fn connected(&self) -> bool {
        matches!(
            self.stage,
            Stage::Request { .. } | Stage::Fallback { hello: Some(_), .. }
        )
    }
}

/// How a pairing request ended without the remote being added.
enum Ended {
    /// The daemon refused the request at once.
    Refused(PairRefusal),
    /// The daemon's answer once the owner answered, or the offer expired.
    Result(PairResult),
    /// The connection closed before the daemon's answer.
    Dropped,
    /// No answer came within the offer's time.
    TimedOut,
}

/// A check of a listed remote's name and addresses from a link: saved only
/// once a connection to them with that remote's key is answered.
pub(super) struct Check {
    token: u64,
    id: RemoteId,
    name: String,
    addresses: Vec<String>,
    hello: Hello,
    until: Duration,
}

/// The revoke probe (decision 22): one `IK` connection to the remote with
/// its key, `hello`, then `link.unpair`, all within [`REVOKE_TIMEOUT`].
pub(super) struct Revoke {
    token: u64,
    id: RemoteId,
    name: String,
    hello: Hello,
    until: Duration,
    /// `link.unpair` was sent.
    unpairing: bool,
}

/// What [`Net`] keeps of the connections beside the links.
#[derive(Default)]
pub(super) struct Attempts {
    probe: Option<Probe>,
    checks: Vec<Check>,
    revokes: Vec<Revoke>,
    next_token: u64,
}

impl Attempts {
    /// When the next of their timeouts is due.
    pub(super) fn next(&self) -> Option<Duration> {
        let probe = self.probe.as_ref().and_then(Probe::next);
        let checks = self.checks.iter().map(|c| c.until.min(c.hello.next()));
        let revokes = self.revokes.iter().map(|r| r.until.min(r.hello.next()));
        probe.into_iter().chain(checks).chain(revokes).min()
    }

    fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }
}

/// What the phone says when it has as many remotes as it keeps.
fn full_note() -> String {
    format!("{MAX_REMOTES} remotes is the most this phone keeps: remove one to pair another")
}

/// What the phone says when a pairing request with `name` ended without
/// adding it.
fn ended_note(name: &str, ended: &Ended) -> String {
    match ended {
        Ended::Refused(PairRefusal::WrongOffer) => format!(
            "{name} refused the request: the link is not from its current flankr pair run; \
             run flankr pair again"
        ),
        Ended::Refused(PairRefusal::Expired) | Ended::Result(PairResult::Expired) => {
            format!("the link from {name} expired; run flankr pair again")
        }
        Ended::Refused(PairRefusal::Busy) => {
            format!("{name} is already pairing another phone; run flankr pair again")
        }
        Ended::Refused(PairRefusal::Malformed) => {
            format!("{name} could not read the pairing request")
        }
        Ended::Refused(other) => format!("{name} refused the request ({other:?})"),
        Ended::Result(PairResult::Refused) => {
            format!("not confirmed on {name}: nothing was added")
        }
        Ended::Result(PairResult::Added) => format!("paired with {name}"),
        Ended::Result(other) => format!("{name} ended the pairing ({other:?})"),
        Ended::Dropped => {
            format!("{name} closed the connection before the pairing was confirmed")
        }
        Ended::TimedOut => format!("{name} did not answer in time; run flankr pair again"),
    }
}

impl<S: Session> Net<S> {
    /// [`NetInput::Pair`](super::NetInput::Pair): reads the link and pairs
    /// with it.
    pub(super) fn pair(&mut self, text: &str) {
        if let Some(p) = self.check_pairing(text) {
            self.begin_pairing(p);
        }
    }

    /// [`NetInput::CancelPairing`](super::NetInput::CancelPairing): ends
    /// the pairing and every address check.
    pub(super) fn cancel_pairing(&mut self) {
        self.end_probe("cancelled");
        for check in std::mem::take(&mut self.attempts.checks) {
            self.close_attempt(check.token);
        }
    }

    /// What the driver said of connection `token` beside the links.
    pub(super) fn attempt_in(&mut self, token: u64, input: AttemptIn) {
        if let Some(probe) = self.attempts.probe.as_mut().filter(|p| p.token == token) {
            match &mut probe.stage {
                Stage::Request {
                    req,
                    address,
                    opened,
                    ..
                } => match input {
                    AttemptIn::Dialed(Ok(())) => {
                        *opened = true;
                        req.handle_dialed(address, Ok(()));
                    }
                    AttemptIn::Dialed(Err(e)) => {
                        log::debug!("pairing request: {address}: {e}");
                        req.handle_dialed(address, Err(std::io::ErrorKind::Other));
                    }
                    AttemptIn::Bytes(bytes) => {
                        let _ = req.handle_input(&bytes);
                    }
                    AttemptIn::Closed => req.handle_eof(),
                },
                Stage::Fallback { hello: Some(h), .. } => h.handle(input),
                _ => return,
            }
            self.pump_probe();
        } else if let Some(check) = self.attempts.checks.iter_mut().find(|c| c.token == token) {
            check.hello.handle(input);
            self.pump_check(token);
        } else if let Some(revoke) = self.attempts.revokes.iter_mut().find(|r| r.token == token) {
            revoke.hello.handle(input);
            self.pump_revoke(token);
        }
    }

    /// The timeouts of the connections beside the links that are due.
    pub(super) fn attempt_timeouts(&mut self) {
        let now = self.now;
        if let Some(probe) = self.attempts.probe.as_mut() {
            match &mut probe.stage {
                Stage::Request {
                    req,
                    address,
                    deadline,
                    asked,
                    ..
                } if now >= *deadline => {
                    if *asked {
                        self.request_ended(Ended::TimedOut);
                    } else {
                        log::debug!("pairing request: {address}: timed out");
                        *deadline = Duration::MAX;
                        req.handle_dialed(address, Err(std::io::ErrorKind::TimedOut));
                        self.pump_probe();
                    }
                }
                Stage::Fallback { hello: Some(h), .. } => {
                    if h.late(now) {
                        log::debug!("probe: hello not answered");
                        self.probe_failed();
                    } else {
                        self.pump_probe();
                    }
                }
                Stage::Fallback {
                    hello: None,
                    retry_at,
                    ..
                } if now >= *retry_at => self.probe_try(),
                _ => {}
            }
        }
        let checks: Vec<(u64, bool)> = self
            .attempts
            .checks
            .iter_mut()
            .map(|c| (c.token, now >= c.until || c.hello.late(now)))
            .collect();
        for (token, over) in checks {
            if over {
                self.check_done(token, false);
            } else {
                self.pump_check(token);
            }
        }
        let revokes: Vec<(u64, bool)> = self
            .attempts
            .revokes
            .iter_mut()
            .map(|r| (r.token, now >= r.until || r.hello.late(now)))
            .collect();
        for (token, over) in revokes {
            if over {
                self.revoke_done(token, false);
            } else {
                self.pump_revoke(token);
            }
        }
    }

    /// The `hello` a probe sends: this client's, with no session to
    /// continue (plan 20261028_01, decision 10).
    fn probe_hello(&self) -> Vec<u8> {
        let request =
            Core::<()>::new(self.config.client.clone(), Arc::default()).probe_hello_request();
        serde_json::to_vec(&request).unwrap_or_default()
    }

    fn close_attempt(&mut self, token: u64) {
        self.out.push(NetOut::Close {
            remote: RemoteKey::Attempt(token),
        });
    }

    /// Starts removing a remote that is not in use: asks it to forget this
    /// phone, then removes it here ([`Net::finish_remove`]).
    pub(super) fn revoke(&mut self, record: &ServerRecord) {
        let id = record.id;
        let key = match self.keys.static_key(&record.key_name) {
            Ok(key) => key,
            Err(e) => {
                log::warn!("remotes: {}'s key: {e}", record.name);
                None
            }
        };
        // No key: nothing can ask, and nothing can use its entry.
        let Some(key) = key else {
            self.revoked.push_back((id, false));
            return;
        };
        let hello = self.probe_hello();
        match Hello::start(key, &record.public_key, &record.addresses, &hello) {
            Ok(hello) => {
                let token = self.attempts.token();
                self.attempts.revokes.push(Revoke {
                    token,
                    id,
                    name: record.name.clone(),
                    hello,
                    until: self.now + REVOKE_TIMEOUT,
                    unpairing: false,
                });
                self.pump_revoke(token);
            }
            Err(e) => {
                log::warn!("remotes: asking {} to forget this phone: {e}", record.name);
                self.revoke_logged(&record.name, false);
                self.revoked.push_back((id, false));
            }
        }
    }

    fn pump_revoke(&mut self, token: u64) {
        let now = self.now;
        loop {
            let Some(r) = self.attempts.revokes.iter_mut().find(|r| r.token == token) else {
                return;
            };
            match r.hello.pump(RemoteKey::Attempt(token), now, &mut self.out) {
                None => return,
                Some(HelloEvent::Ended) => return self.revoke_done(token, false),
                Some(HelloEvent::Answer(answer)) if r.unpairing => {
                    if answer.id == Some(Id::Number(2)) {
                        return self.revoke_done(token, answer.error.is_none());
                    }
                }
                // `hello` was answered: `link.unpair`.
                Some(HelloEvent::Answer(_)) => {
                    let request = Request::new(
                        Id::Number(2),
                        methods::LINK_UNPAIR,
                        common::LinkUnpairParams {},
                    );
                    let sent = serde_json::to_vec(&request)
                        .ok()
                        .is_some_and(|m| r.hello.conn.send(KIND_JSON.into(), &m).is_ok());
                    if !sent {
                        return self.revoke_done(token, false);
                    }
                    r.unpairing = true;
                    r.hello.deadline = now + UNPAIR_WAIT;
                }
            }
        }
    }

    fn revoke_done(&mut self, token: u64, daemon: bool) {
        let Some(at) = self.attempts.revokes.iter().position(|r| r.token == token) else {
            return;
        };
        let revoke = self.attempts.revokes.remove(at);
        self.close_attempt(token);
        self.revoke_logged(&revoke.name, daemon);
        self.revoked.push_back((revoke.id, daemon));
    }

    fn revoke_logged(&self, name: &str, daemon: bool) {
        log::info!(
            "remotes: {name} {}",
            if daemon {
                "forgot this phone"
            } else {
                "was not reached; removed here only"
            }
        );
    }

    /// Ends the address check of `id`, if any.
    pub(super) fn end_check(&mut self, id: RemoteId) {
        let ended: Vec<u64> = self
            .attempts
            .checks
            .iter()
            .filter(|c| c.id == id)
            .map(|c| c.token)
            .collect();
        self.attempts.checks.retain(|c| c.id != id);
        for token in ended {
            self.close_attempt(token);
        }
    }

    /// Ends the pairing probe, if any, deleting the key it made for a
    /// remote that is not in the list.
    pub(super) fn end_probe(&mut self, why: &str) {
        let Some(probe) = self.attempts.probe.take() else {
            return;
        };
        if probe.connected() {
            self.close_attempt(probe.token);
        }
        log::info!("pairing with {}: {why}", probe.record.name);
        if let Err(e) = self.keys.delete_static_key(&probe.record.key_name) {
            log::warn!("pairing: deleting the probe's key: {e}");
        }
    }

    /// Whether the pairing in progress is of `id`.
    pub(super) fn pairing(&self, id: RemoteId) -> bool {
        self.attempts
            .probe
            .as_ref()
            .is_some_and(|p| p.record.id == id)
    }

    /// An address check ended: the link's name and addresses are saved if
    /// they were reached; otherwise the old ones stay.
    fn check_done(&mut self, token: u64, reached: bool) {
        let Some(at) = self.attempts.checks.iter().position(|c| c.token == token) else {
            return;
        };
        let check = self.attempts.checks.remove(at);
        self.close_attempt(token);
        if self.removing.contains(&check.id) {
            return;
        }
        let Some(listed) = self.remotes.get_mut(check.id) else {
            return;
        };
        if !reached {
            let name = listed.name.clone();
            log::info!("pairing: {name} was not reached at the link's addresses; unchanged");
            self.emit(NetEvent::PairFailed(format!(
                "{name} was not reached at the addresses in the link, so its addresses \
                 are unchanged"
            )));
            return;
        }
        listed.name = check.name.clone();
        listed.addresses = check.addresses.clone();
        if !self.write_remotes() {
            return;
        }
        log::info!(
            "pairing: already paired with {}; addresses updated",
            check.name
        );
        self.emit(NetEvent::RemoteUpdated {
            id: check.id,
            name: check.name,
        });
        self.show_remotes();
    }

    fn pump_check(&mut self, token: u64) {
        let now = self.now;
        let Some(c) = self.attempts.checks.iter_mut().find(|c| c.token == token) else {
            return;
        };
        match c.hello.pump(RemoteKey::Attempt(token), now, &mut self.out) {
            None => {}
            Some(HelloEvent::Answer(answer)) => self.check_done(token, answer.error.is_none()),
            Some(HelloEvent::Ended) => self.check_done(token, false),
        }
    }

    /// The probe's `hello` was answered: the remote goes into the list,
    /// active only if none was (decisions 8 and 10).
    fn paired(&mut self, probe: Probe) {
        if probe.connected() {
            self.close_attempt(probe.token);
        }
        let mut record = probe.record;
        record.paired_at = Some(self.unix);
        if probe.listed {
            match self.remotes.get_mut(record.id) {
                Some(listed) => *listed = record.clone(),
                None => self.remotes.list.push(record.clone()),
            }
        } else {
            if self.remotes.list.len() >= MAX_REMOTES {
                let _ = self.keys.delete_static_key(&record.key_name);
                self.emit(NetEvent::PairFailed(full_note()));
                return;
            }
            self.remotes.list.push(record.clone());
        }
        let first = self.remotes.active.is_none();
        if first {
            self.remotes.active = Some(record.id);
        }
        if !self.write_remotes() {
            return;
        }
        log::info!(
            "remotes: paired with {} ({}){}",
            record.name,
            record.id.fingerprint(),
            if first { ", now in use" } else { "" }
        );
        self.emit(NetEvent::Paired {
            name: self.config.device_name.clone(),
        });
        // Its link, in the background unless it is the first; the first
        // takes the app's place from the local socket's.
        self.add_links();
        if first {
            self.promote(LinkKey::Remote(record.id));
        }
        self.drop_links();
        self.show_remotes();
    }

    /// Reads a pairing input before any connection is made. A refusal is
    /// given as [`NetEvent::PairFailed`]. Without
    /// [`NetConfig::loopback_pairing`](super::NetConfig::loopback_pairing),
    /// the link's loopback addresses are dropped, and a link with nothing
    /// else is refused as [`NetEvent::PairLocalOnly`] (plan 20261028_01,
    /// the 2026-11-03 00:07 EST amendment, item 1).
    fn check_pairing(&mut self, text: &str) -> Option<Pairing> {
        let p = match scan::read(text) {
            Ok(p) => p,
            Err(why) => {
                self.emit(NetEvent::PairFailed(why));
                return None;
            }
        };
        if self.config.loopback_pairing {
            return Some(p);
        }
        let server = p.server.clone();
        let before = p.payload.addresses.len();
        match p.without_loopback() {
            Some(p) => {
                let dropped = before - p.payload.addresses.len();
                if dropped > 0 {
                    log::info!(
                        "pairing: {dropped} loopback address(es) dropped from the link for {}",
                        p.server
                    );
                }
                Some(p)
            }
            None => {
                log::info!(
                    "pairing: every address in the link for {server} is a loopback one; \
                     not connecting"
                );
                self.emit(NetEvent::PairLocalOnly { server });
                None
            }
        }
    }

    /// Pairs with `p` beside the open connection (decisions 10-12 and the
    /// 14:37 EDT amendment). The same link again gives what it showed
    /// again, keeping the pairing and its key; a new link (a new offer) for
    /// the daemon being paired keeps the key and starts the request over. A
    /// listed remote whose key this phone has gets an address check; a new
    /// one (or a listed one whose key is missing) gets its key and, for a
    /// link with an offer, a pairing request, else the device-code
    /// fallback. Nothing new is stored until the daemon adds the key.
    fn begin_pairing(&mut self, p: Pairing) {
        let server_key = p.payload.server_key;
        let offer = p.payload.offer;
        let id = RemoteId::of(&server_key);
        let kept = match self
            .attempts
            .probe
            .take_if(|probe| probe.record.public_key == server_key)
        {
            Some(probe) if probe.offer == offer => {
                log::info!(
                    "pairing: already pairing with {}; it stays",
                    probe.record.name
                );
                if let Some(shown) = probe.shown.clone() {
                    self.emit(shown);
                }
                self.attempts.probe = Some(probe);
                return;
            }
            Some(probe) => {
                // A new `flankr pair` run's link: the key stays.
                log::info!(
                    "pairing: a new link for {}; asking again with the same key",
                    probe.record.name
                );
                if probe.connected() {
                    self.close_attempt(probe.token);
                }
                Some((probe.record.key_name, probe.key))
            }
            None => {
                self.end_probe("replaced by a new pairing");
                None
            }
        };
        let offered = ServerRecord::new(p.server.clone(), server_key, p.payload.addresses);
        let listed = match self.remotes.get(id) {
            Some(listed) if listed.public_key != server_key => {
                self.drop_kept(kept);
                self.emit(NetEvent::PairFailed(
                    "a remote with the same id is already paired".to_string(),
                ));
                return;
            }
            Some(listed) => Some(listed.clone()),
            None => None,
        };
        let record = match listed {
            Some(listed) => {
                // A kept key is the pairing's, under the listed name: the
                // listed key itself was missing.
                if kept.is_none() {
                    match self.keys.static_key(&listed.key_name) {
                        Ok(Some(key)) => {
                            self.check_addresses(&listed, offered.name, offered.addresses, key);
                            return;
                        }
                        Ok(None) => {
                            log::info!("pairing: {}'s key is missing; pairing again", listed.name)
                        }
                        Err(e) => {
                            log::warn!("pairing: {}'s key: {e}; pairing again", listed.name)
                        }
                    }
                }
                // Saved with the link's name and addresses only once the
                // daemon adds the key.
                self.end_check(id);
                ServerRecord {
                    name: offered.name,
                    addresses: offered.addresses,
                    ..listed
                }
            }
            None if self.remotes.list.len() >= MAX_REMOTES => {
                self.drop_kept(kept);
                self.emit(NetEvent::PairFailed(full_note()));
                return;
            }
            None => offered,
        };
        if !DeviceCode::valid_name(&self.config.device_name) {
            self.drop_kept(kept);
            self.emit(NetEvent::PairFailed(format!(
                "the device name '{}': {}",
                self.config.device_name,
                link::PairingStringError::BadName
            )));
            return;
        }
        let listed = self.remotes.get(id).is_some();
        let key = match kept {
            Some((_, key)) => key,
            None => match self.keys.generate_static_key(&record.key_name) {
                Ok(key) => key,
                Err(e) => {
                    self.emit(NetEvent::PairFailed(format!("this client's key: {e}")));
                    return;
                }
            },
        };
        let token = self.attempts.token();
        self.attempts.probe = Some(Probe {
            token,
            record,
            listed,
            key,
            offer,
            shown: None,
            stage: Stage::Starting,
        });
        match offer {
            Some(offer) => self.request(offer),
            None => self.fallback(),
        }
    }

    /// Deletes the key a replaced pairing kept, when the new link is
    /// refused after all.
    fn drop_kept(&mut self, kept: Option<(String, Arc<dyn StaticKey>)>) {
        if let Some((name, _)) = kept
            && let Err(e) = self.keys.delete_static_key(&name)
        {
            log::warn!("pairing: deleting the pairing's key: {e}");
        }
    }

    /// Sends the pairing request of the probe in progress to its link's
    /// addresses, in order, over `NK` (the 14:37 EDT amendment, item 1):
    /// [`Net::asked`] once the daemon holds it, then [`Net::paired`] or its
    /// end with the owner's answer; [`Net::unreachable`] if no address
    /// answered it.
    fn request(&mut self, offer: [u8; OFFER_LEN]) {
        let Some(probe) = self.attempts.probe.as_mut() else {
            return;
        };
        log::info!(
            "pairing with {} ({}); sending the request",
            probe.record.name,
            probe.record.id.fingerprint()
        );
        let payload = libhardline::proto::PairingPayload {
            server_key: probe.record.public_key,
            addresses: probe.record.addresses.clone(),
            offer: Some(offer),
        };
        match PairRequest::dial(
            &FLANKR_PROFILE,
            &payload,
            &probe.key.public(),
            &self.config.device_name,
        ) {
            Ok(req) => {
                probe.stage = Stage::Request {
                    req: Box::new(req),
                    address: String::new(),
                    deadline: Duration::MAX,
                    opened: false,
                    asked: false,
                };
                self.pump_probe();
            }
            Err(e) => {
                let why = format!("the pairing request: {e}");
                self.end_probe(&why);
                self.emit(NetEvent::PairFailed(why));
            }
        }
    }

    /// Carries out what the pairing's connection asks.
    fn pump_probe(&mut self) {
        let now = self.now;
        loop {
            let Some(probe) = self.attempts.probe.as_mut() else {
                return;
            };
            let remote = RemoteKey::Attempt(probe.token);
            match &mut probe.stage {
                Stage::Request {
                    req,
                    address,
                    deadline,
                    opened,
                    asked,
                } => {
                    let Some(output) = req.poll_output() else {
                        return;
                    };
                    match output {
                        LinkOutput::Transmit(bytes) => self.out.push(NetOut::Write {
                            remote,
                            bytes,
                            transfer: None,
                        }),
                        LinkOutput::Dial(to) => {
                            address.clone_from(&to);
                            *deadline = now + HANDSHAKE_TIMEOUT;
                            self.out.push(NetOut::Dial {
                                remote,
                                to: super::Dial::Tcp(to),
                            });
                        }
                        LinkOutput::Event(LinkEvent::PairAck(PairAck::Accepted {
                            expires_in_secs,
                        })) => {
                            *asked = true;
                            *deadline = now
                                + Duration::from_secs(u64::from(expires_in_secs))
                                + RESULT_GRACE;
                            let address = address.clone();
                            self.asked(address, expires_in_secs);
                        }
                        LinkOutput::Event(LinkEvent::PairAck(PairAck::Refused(reason))) => {
                            return self.request_ended(Ended::Refused(reason));
                        }
                        LinkOutput::Event(LinkEvent::Paired {
                            result: PairResult::Added,
                        }) => {
                            if let Some(probe) = self.attempts.probe.take() {
                                self.paired(probe);
                            }
                            return;
                        }
                        LinkOutput::Event(LinkEvent::Paired { result }) => {
                            return self.request_ended(Ended::Result(result));
                        }
                        LinkOutput::Event(LinkEvent::Closed(reason)) => {
                            log::debug!("pairing request: {reason}");
                            if *asked {
                                return self.request_ended(Ended::Dropped);
                            }
                            let opened = *opened;
                            return self.unreachable(opened);
                        }
                        _ => {}
                    }
                }
                Stage::Fallback { hello: Some(h), .. } => {
                    match h.pump(remote, now, &mut self.out) {
                        None => return,
                        Some(HelloEvent::Answer(answer)) if answer.error.is_none() => {
                            if let Some(probe) = self.attempts.probe.take() {
                                self.paired(probe);
                            }
                            return;
                        }
                        Some(HelloEvent::Answer(answer)) => {
                            log::warn!("probe: hello refused: {:?}", answer.error);
                            return self.probe_failed();
                        }
                        Some(HelloEvent::Ended) => return self.probe_failed(),
                    }
                }
                _ => return,
            }
        }
    }

    /// The pairing request ended with nothing added.
    fn request_ended(&mut self, ended: Ended) {
        let Some(probe) = self.attempts.probe.as_ref() else {
            return;
        };
        let why = ended_note(&probe.record.name, &ended);
        self.end_probe(&why);
        self.emit(NetEvent::PairFailed(why));
    }

    /// The daemon holds the pairing's request: its six words are shown.
    fn asked(&mut self, address: String, expires_in_secs: u16) {
        let Some(probe) = self.attempts.probe.as_mut() else {
            return;
        };
        let Some(offer) = probe.offer else {
            return;
        };
        let server_key = probe.record.public_key;
        log::info!(
            "pairing: {} at {address} holds the request ({expires_in_secs} s left); \
             waiting for yes on it",
            probe.record.name
        );
        let shown = NetEvent::PairingWords {
            server: probe.record.name.clone(),
            address,
            words: Some(link::pairing_words_text(
                &server_key,
                &offer,
                &probe.key.public(),
            )),
            fingerprint: link::fingerprint_words_text(&server_key),
            fingerprint_hex: crate::keys::fingerprint_hex(&server_key),
            expires_in_secs: Some(expires_in_secs),
            fallback: None,
        };
        probe.shown = Some(shown.clone());
        self.emit(shown);
    }

    /// No address answered the pairing's request. With a TCP connection
    /// `opened` to one of them, the device-code fallback; else the pairing
    /// ends, since the fallback's probe would need the same addresses (the
    /// 2026-11-03 00:07 EST amendment, item 2).
    fn unreachable(&mut self, opened: bool) {
        let Some(probe) = self.attempts.probe.as_ref() else {
            return;
        };
        if opened {
            log::info!("pairing: the request reached no daemon; the device code instead");
            self.close_attempt(probe.token);
            self.fallback();
            return;
        }
        let server = probe.record.name.clone();
        let addresses = probe.record.addresses.clone();
        self.end_probe("no address could be reached; no device code");
        self.emit(NetEvent::PairUnreachable { server, addresses });
    }

    /// The device-code fallback of the pairing in progress (the 14:37 EDT
    /// amendment, item 2): its device code, the six words for its key and
    /// the link's offer (none without an offer), and a probe that tries
    /// `IK` until the daemon knows the key.
    fn fallback(&mut self) {
        let Some(probe) = self.attempts.probe.as_ref() else {
            return;
        };
        let server_key = probe.record.public_key;
        let code = DeviceCode {
            key: probe.key.public(),
            name: self.config.device_name.clone(),
        }
        .encode(&server_key);
        let code = match code {
            Ok(code) => code,
            Err(e) => {
                let why = format!("the device name '{}': {e}", self.config.device_name);
                self.end_probe(&why);
                self.emit(NetEvent::PairFailed(why));
                return;
            }
        };
        let (now, window) = (self.now, self.config.pairing_window);
        let Some(probe) = self.attempts.probe.as_mut() else {
            return;
        };
        log::info!(
            "pairing with {} ({}); waiting for the device code to be added",
            probe.record.name,
            probe.record.id.fingerprint()
        );
        probe.stage = Stage::Fallback {
            hello: None,
            until: now + window,
            retry_at: now,
        };
        let device_key = probe.key.public();
        let shown = NetEvent::PairingWords {
            server: probe.record.name.clone(),
            address: probe.record.addresses.first().cloned().unwrap_or_default(),
            words: probe
                .offer
                .map(|offer| link::pairing_words_text(&server_key, &offer, &device_key)),
            fingerprint: link::fingerprint_words_text(&server_key),
            fingerprint_hex: crate::keys::fingerprint_hex(&server_key),
            expires_in_secs: None,
            fallback: Some(DeviceCodeFallback {
                code,
                replace: probe.listed,
            }),
        };
        probe.shown = Some(shown.clone());
        self.probe_try();
        self.emit(shown);
    }

    /// One try of the fallback's probe (decision 10): `IK` with `hello` to
    /// the addresses in order.
    fn probe_try(&mut self) {
        let hello = self.probe_hello();
        let Some(probe) = self.attempts.probe.as_mut() else {
            return;
        };
        let started = Hello::start(
            Arc::clone(&probe.key),
            &probe.record.public_key,
            &probe.record.addresses,
            &hello,
        );
        let Stage::Fallback { hello: slot, .. } = &mut probe.stage else {
            return;
        };
        match started {
            Ok(h) => {
                *slot = Some(h);
                self.pump_probe();
            }
            Err(e) => {
                log::debug!("probe: {e}");
                self.probe_failed();
            }
        }
    }

    /// A try of the fallback's probe was not answered: another after
    /// [`PAIRING_RETRY`], until its window ends.
    fn probe_failed(&mut self) {
        let now = self.now;
        let Some(probe) = self.attempts.probe.as_mut() else {
            return;
        };
        let token = probe.token;
        let Stage::Fallback {
            hello,
            until,
            retry_at,
        } = &mut probe.stage
        else {
            return;
        };
        let was = hello.take().is_some();
        let gave_up = now >= *until;
        if !gave_up {
            *retry_at = now + PAIRING_RETRY.min(*until - now);
        }
        let server = probe.record.name.clone();
        if was {
            self.close_attempt(token);
        }
        if gave_up {
            self.end_probe("not accepted in time");
            self.emit(NetEvent::PairFailed(format!(
                "{server} did not accept this phone's code in time; pair again"
            )));
        }
    }

    /// Checks `listed`'s `name` and `addresses` from a link with one `IK`
    /// connection to them, with this phone's `key` for it, replacing any
    /// check of it in progress. Nothing is saved until it is answered; the
    /// same name and addresses need no check.
    fn check_addresses(
        &mut self,
        listed: &ServerRecord,
        name: String,
        addresses: Vec<String>,
        key: Arc<dyn StaticKey>,
    ) {
        let id = listed.id;
        self.end_check(id);
        if listed.name == name && listed.addresses == addresses {
            log::info!("pairing: already paired with {name}; nothing changed");
            self.emit(NetEvent::RemoteUpdated { id, name });
            self.show_remotes();
            return;
        }
        log::info!(
            "pairing: already paired with {}; checking the link's addresses",
            listed.name
        );
        let token = self.attempts.token();
        let hello = self.probe_hello();
        let hello = match Hello::start(key, &listed.public_key, &addresses, &hello) {
            Ok(hello) => hello,
            Err(e) => {
                log::debug!("check: {e}");
                return self.check_failed_at_once(listed.name.clone());
            }
        };
        self.attempts.checks.push(Check {
            token,
            id,
            name,
            addresses,
            hello,
            until: self.now + CHECK_TIMEOUT,
        });
        self.pump_check(token);
    }

    /// A check that could not start: as one not answered.
    fn check_failed_at_once(&mut self, name: String) {
        log::info!("pairing: {name} was not reached at the link's addresses; unchanged");
        self.emit(NetEvent::PairFailed(format!(
            "{name} was not reached at the addresses in the link, so its addresses \
             are unchanged"
        )));
    }
}
