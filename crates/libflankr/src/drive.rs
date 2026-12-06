//! Running [`Net`] over a runtime (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md,
//! the 2026-12-05 19:11 EST amendment, item 3): the [`Runtime`] and
//! [`Stream`] traits, with native `async fn`, and [`drive`], which carries
//! out what `Net` asks on them.
//!
//! The traits need no runtime of their own: the `tokio` and `async-io`
//! features give one each ([`runtime`](crate::runtime)), and an app can
//! write its own. An app with its own event loop can instead feed `Net`
//! itself, as [`drive`] does.
//!
//! `drive` runs every connection in its own future, all polled by the one
//! future it returns: it spawns nothing, so it runs on any executor, a
//! current-thread one included. Its future is `Send` only when the
//! runtime's are, which native `async fn` in traits does not promise, so
//! run it with `block_on` or on a local task set.

use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::task::Poll;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_core::Stream as InputStream;

use crate::net::{Dial, Net, NetIn, NetOut, RemoteKey, Session};

/// What [`drive`] runs on: dialing, sleeping and the clock.
// Native `async fn`, as the plan chose: the futures' `Send` is not
// promised, and `drive` does not need it.
#[allow(async_fn_in_trait)]
pub trait Runtime {
    /// A connection, to the daemon's socket or over TCP.
    type Stream: Stream;

    /// Connects to `to`: a Unix socket's path or a TCP `host:port`.
    async fn dial(&self, to: &Dial) -> std::io::Result<Self::Stream>;

    /// Returns at `at` on [`now`](Self::now)'s clock (at once if it is
    /// past).
    async fn sleep_until(&self, at: Duration);

    /// The time on a monotonic clock that started with the runtime.
    fn now(&self) -> Duration;
}

/// A connection, split into the halves [`drive`] reads and writes at
/// once: a write the other side is slow to take never holds back what it
/// sends.
pub trait Stream {
    /// The half that reads.
    type Read: ReadHalf;
    /// The half that writes.
    type Write: WriteHalf;

    /// The two halves; dropping both closes the connection.
    fn split(self) -> (Self::Read, Self::Write);
}

/// A connection's reading half.
// Native `async fn`, as the plan chose: the futures' `Send` is not
// promised, and `drive` does not need it.
#[allow(async_fn_in_trait)]
pub trait ReadHalf {
    /// Reads into `buf`; `0` is the end.
    async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize>;
}

/// A connection's writing half.
#[allow(async_fn_in_trait)]
pub trait WriteHalf {
    /// Writes all of `bytes`.
    async fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()>;
}

/// What one connection tells the driver.
enum Heard {
    Dialed,
    DialFailed(String),
    Bytes(Vec<u8>),
    Written(Option<u32>),
    Closed,
}

/// What the driver asks of one connection.
enum Ask {
    Write(Vec<u8>, Option<u32>),
    Close,
}

/// The size of each read.
const READ_SIZE: usize = 64 * 1024;

/// How many things the connections did are given in a row while an input
/// waits: what the daemons said goes first, so an input acts on the
/// state as it stands, but a busy connection does not hold the app's
/// inputs back for long.
const HEARD_BURST: u32 = 64;

/// Runs `net` on `runtime` until `inputs` ends: starts it, gives it each
/// input from the app as [`NetIn::Input`], what its connections do, and
/// the time, carries out the [`NetOut`]s it gives, and hands each event
/// to `events`. Gives the machine back at the end; its connections are
/// closed.
///
/// Before each input, each thing a connection does, and each wake, `net`
/// is given [`NetIn::Tick`] with [`Runtime::now`] and the Unix time.
pub async fn drive<S, R, I, E>(mut net: Net<S>, runtime: &R, inputs: I, mut events: E) -> Net<S>
where
    S: Session,
    R: Runtime,
    I: InputStream<Item = S::Input>,
    E: FnMut(S::Event),
{
    let (heard_tx, heard_rx) = async_channel::unbounded::<(RemoteKey, u64, Heard)>();
    let mut heard_rx = pin!(heard_rx);
    let mut inputs = pin!(inputs);
    // Each remote's connection: its generation and where to ask it.
    let mut asks: Vec<(RemoteKey, u64, async_channel::Sender<Ask>)> = Vec::new();
    let mut conns: Vec<Pin<Box<dyn Future<Output = ()> + '_>>> = Vec::new();
    let mut generation = 0u64;
    let mut wake = Duration::ZERO;
    // Things the connections did given since the last input.
    let mut burst = 0u32;
    // Whether the runtime had its turn since the last thing given.
    let mut yielded = false;
    let mut outs = net.start(runtime.now(), unix_now());
    loop {
        for out in outs.drain(..) {
            match out {
                NetOut::Dial { remote, to } => {
                    generation += 1;
                    let (ask_tx, ask_rx) = async_channel::unbounded();
                    // A new connection ends the one it replaces.
                    asks.retain(|(r, _, _)| *r != remote);
                    asks.push((remote, generation, ask_tx));
                    conns.push(Box::pin(connection(
                        runtime,
                        to,
                        ask_rx,
                        heard_tx.clone(),
                        remote,
                        generation,
                    )));
                }
                NetOut::Write {
                    remote,
                    bytes,
                    transfer,
                } => {
                    if let Some((_, _, tx)) = asks.iter().find(|(r, _, _)| *r == remote) {
                        let _ = tx.try_send(Ask::Write(bytes, transfer));
                    }
                }
                NetOut::Close { remote } => {
                    if let Some(at) = asks.iter().position(|(r, _, _)| *r == remote) {
                        let (_, _, tx) = asks.remove(at);
                        let _ = tx.try_send(Ask::Close);
                    }
                }
                NetOut::WakeAt(at) => wake = at,
                NetOut::Event(event) => events(event),
            }
        }
        enum Woke<T> {
            Input(Option<T>),
            Heard(RemoteKey, u64, Heard),
            Time,
        }
        let woke = {
            let mut sleep = pin!(runtime.sleep_until(wake));
            poll_fn(|cx| {
                // The connections first, so what has come is heard before
                // the next input.
                conns.retain_mut(|c| c.as_mut().poll(cx).is_pending());
                if burst < HEARD_BURST
                    && let Poll::Ready(Some((remote, generation, heard))) =
                        heard_rx.as_mut().poll_next(cx)
                {
                    burst += 1;
                    yielded = false;
                    return Poll::Ready(Woke::Heard(remote, generation, heard));
                }
                // The runtime's turn before an input: a runtime that learns
                // of what came on a socket only when it gets the thread
                // (tokio's) is given it, so data already come is read
                // first.
                if !yielded {
                    yielded = true;
                    cx.waker().wake_by_ref();
                    return Poll::Pending;
                }
                if let Poll::Ready(input) = inputs.as_mut().poll_next(cx) {
                    burst = 0;
                    yielded = false;
                    return Poll::Ready(Woke::Input(input));
                }
                burst = 0;
                if let Poll::Ready(Some((remote, generation, heard))) =
                    heard_rx.as_mut().poll_next(cx)
                {
                    burst += 1;
                    yielded = false;
                    return Poll::Ready(Woke::Heard(remote, generation, heard));
                }
                if sleep.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(Woke::Time);
                }
                Poll::Pending
            })
            .await
        };
        let tick = NetIn::Tick {
            now: runtime.now(),
            unix: unix_now(),
        };
        outs = net.handle(tick);
        let input = match woke {
            Woke::Input(None) => break,
            Woke::Input(Some(input)) => NetIn::Input(input),
            Woke::Time => continue,
            Woke::Heard(remote, generation, heard) => {
                // Nothing more is given of a connection that was replaced
                // or closed.
                if !asks
                    .iter()
                    .any(|(r, g, _)| *r == remote && *g == generation)
                {
                    continue;
                }
                match heard {
                    Heard::Dialed => NetIn::Dialed { remote },
                    Heard::DialFailed(error) => NetIn::DialFailed { remote, error },
                    Heard::Bytes(bytes) => NetIn::Bytes { remote, bytes },
                    Heard::Written(transfer) => NetIn::Written { remote, transfer },
                    Heard::Closed => {
                        asks.retain(|(r, _, _)| *r != remote);
                        NetIn::Closed { remote }
                    }
                }
            }
        };
        outs.extend(net.handle(input));
    }
    for (_, _, tx) in asks {
        let _ = tx.try_send(Ask::Close);
    }
    net
}

/// The seconds since the Unix epoch.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// One connection: dials `to`, then reads, and writes as asked, at once,
/// until it ends or is closed. A dial or read ended by a close reports
/// nothing.
async fn connection<R: Runtime>(
    runtime: &R,
    to: Dial,
    asks: async_channel::Receiver<Ask>,
    heard: async_channel::Sender<(RemoteKey, u64, Heard)>,
    remote: RemoteKey,
    generation: u64,
) {
    let tell = |h: Heard| {
        let _ = heard.try_send((remote, generation, h));
    };
    let dialed = {
        let dial = pin!(runtime.dial(&to));
        let ask = pin!(asks.recv());
        match first(dial, ask).await {
            Either::A(dialed) => dialed,
            // Closed or replaced while dialing.
            Either::B(_) => return,
        }
    };
    let stream = match dialed {
        Ok(stream) => {
            tell(Heard::Dialed);
            stream
        }
        Err(e) => {
            tell(Heard::DialFailed(describe(&to, &e)));
            return;
        }
    };
    let (mut read, mut write) = stream.split();
    // Reads, until the end.
    let reader = async {
        let mut buf = vec![0u8; READ_SIZE];
        loop {
            match read.read(&mut buf).await {
                Ok(0) | Err(_) => return tell(Heard::Closed),
                Ok(n) => tell(Heard::Bytes(buf[..n].to_vec())),
            }
        }
    };
    // Writes what is asked, one at a time, until a close.
    let writer = async {
        while let Ok(Ask::Write(bytes, transfer)) = asks.recv().await {
            if write.write_all(&bytes).await.is_err() {
                return tell(Heard::Closed);
            }
            tell(Heard::Written(transfer));
        }
    };
    // Side by side; the connection ends with either.
    first(pin!(reader), pin!(writer)).await;
}

fn describe(to: &Dial, e: &std::io::Error) -> String {
    match to {
        Dial::Unix(path) => format!("{}: {e}", path.display()),
        Dial::Tcp(addr) => format!("{addr}: {e}"),
    }
}

enum Either<A, B> {
    A(A),
    B(B),
}

/// Whichever of `a` and `b` is ready first, `a` when both are.
async fn first<A: Future, B: Future>(
    mut a: Pin<&mut A>,
    mut b: Pin<&mut B>,
) -> Either<A::Output, B::Output> {
    poll_fn(|cx| {
        if let Poll::Ready(v) = a.as_mut().poll(cx) {
            return Poll::Ready(Either::A(v));
        }
        if let Poll::Ready(v) = b.as_mut().poll(cx) {
            return Poll::Ready(Either::B(v));
        }
        Poll::Pending
    })
    .await
}

#[cfg(all(test, any(feature = "tokio", feature = "async-io")))]
mod tests {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::thread;

    use libflankr_proto::link::{
        FLANKR_PROFILE, KIND_JSON, MODE_PAIR, MODE_RECONNECT, PairAck, PairResult, PairingPayload,
        StaticKeypair, generate_keypair,
    };
    use libflankr_proto::{Id, Notification, Response};
    use libhardline::{
        Connection, Event as LinkEvent, Output as LinkOutput, PairEvent, PairOutput, PairSession,
    };

    use super::*;
    use crate::net::tests::{Ev, In, OFFER, Test, machine};
    use crate::net::{NetEvent, NetInput};

    fn copy(key: &StaticKeypair) -> StaticKeypair {
        StaticKeypair {
            private: key.private,
            public: key.public,
        }
    }

    fn mode(s: &mut TcpStream) -> u8 {
        let mut mode = [0u8; 1];
        s.read_exact(&mut mode).unwrap();
        mode[0]
    }

    /// Feeds what the phone sends to `p` until `done` says so of an event.
    fn pairing(
        s: &mut TcpStream,
        p: &mut PairSession,
        mut done: impl FnMut(&mut PairSession, PairEvent) -> bool,
    ) {
        let mut buf = [0u8; 4096];
        loop {
            while let Some(o) = p.poll_output() {
                match o {
                    PairOutput::Transmit(b) => s.write_all(&b).unwrap(),
                    PairOutput::Event(e) => {
                        if done(p, e) {
                            while let Some(PairOutput::Transmit(b)) = p.poll_output() {
                                s.write_all(&b).unwrap();
                            }
                            return;
                        }
                    }
                    _ => {}
                }
            }
            let n = s.read(&mut buf).unwrap();
            assert!(n > 0, "the phone closed the pairing");
            p.handle_input(&buf[..n]).unwrap();
        }
    }

    /// Feeds what the phone sends to `c` until it is ready, authorizing it;
    /// gives the `hello` it carried.
    fn link(s: &mut TcpStream, c: &mut Connection) -> Vec<u8> {
        let mut buf = [0u8; 4096];
        loop {
            while let Some(o) = c.poll_output() {
                match o {
                    LinkOutput::Transmit(b) => s.write_all(&b).unwrap(),
                    LinkOutput::Event(LinkEvent::Authorize { .. }) => c.authorize(true).unwrap(),
                    LinkOutput::Event(LinkEvent::Ready { first, .. }) => {
                        while let Some(LinkOutput::Transmit(b)) = c.poll_output() {
                            s.write_all(&b).unwrap();
                        }
                        return first;
                    }
                    _ => {}
                }
            }
            let n = s.read(&mut buf).unwrap();
            assert!(n > 0, "the phone closed the link");
            c.handle_input(&buf[..n]).unwrap();
        }
    }

    fn answer_hello(s: &mut TcpStream, c: &mut Connection) {
        let answer = Response::ok(Id::Number(1), serde_json::json!({}));
        c.send(KIND_JSON.into(), &serde_json::to_vec(&answer).unwrap())
            .unwrap();
        while let Some(o) = c.poll_output() {
            if let LinkOutput::Transmit(b) = o {
                s.write_all(&b).unwrap();
            }
        }
    }

    /// A daemon on `listener`: one pairing request, added; then the link,
    /// closed once `hello` is answered; then the link again. On that one,
    /// at `poke` it sends a notification without reading what the phone
    /// sends, then at `done` reads it all.
    fn daemon(
        listener: TcpListener,
        server: StaticKeypair,
        poke: mpsc::Receiver<()>,
        done: mpsc::Receiver<()>,
    ) {
        let (mut s, _) = listener.accept().unwrap();
        assert_eq!(mode(&mut s), MODE_PAIR);
        let mut p = PairSession::new(&FLANKR_PROFILE, copy(&server)).unwrap();
        pairing(&mut s, &mut p, |p, e| {
            assert!(matches!(e, PairEvent::Request { .. }));
            p.ack(PairAck::Accepted {
                expires_in_secs: 300,
            })
            .unwrap();
            p.result(PairResult::Added).unwrap();
            true
        });
        drop(s);
        for last in [false, true] {
            let (mut s, _) = listener.accept().unwrap();
            assert_eq!(mode(&mut s), MODE_RECONNECT);
            let mut c = Connection::server(&FLANKR_PROFILE, copy(&server)).unwrap();
            let hello = link(&mut s, &mut c);
            assert!(String::from_utf8_lossy(&hello).contains("\"hello\""));
            answer_hello(&mut s, &mut c);
            if last {
                poke.recv().unwrap();
                // The phone is writing megabytes no one reads.
                thread::sleep(Duration::from_millis(200));
                let note = Notification::new("x", serde_json::json!({}));
                c.send(KIND_JSON.into(), &serde_json::to_vec(&note).unwrap())
                    .unwrap();
                while let Some(o) = c.poll_output() {
                    if let LinkOutput::Transmit(b) = o {
                        s.write_all(&b).unwrap();
                    }
                }
                let _ = done.recv();
            }
        }
    }

    /// Pairs through `run` (which drives the machine on a runtime) with
    /// the daemon above, and is reconnected after the daemon closes; then
    /// hears the daemon while a write to it is stuck.
    fn pair_and_reconnect(
        run: impl FnOnce(Net<Test>, async_channel::Receiver<In>, mpsc::Sender<Ev>) + Send + 'static,
    ) {
        let server = generate_keypair().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let link = PairingPayload {
            server_key: server.public,
            addresses: vec![address],
            offer: Some(OFFER),
        }
        .encode()
        .unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let (poke_tx, poke_rx) = mpsc::channel();
        let daemon = thread::spawn(move || daemon(listener, server, poke_rx, done_rx));
        let (net, log, stored, _held) = machine(Vec::new(), HashMap::new());
        let (input_tx, input_rx) = async_channel::unbounded();
        let (event_tx, events) = mpsc::channel();
        let driver = thread::spawn(move || run(net, input_rx, event_tx));
        input_tx.try_send(In::Net(NetInput::Pair(link))).unwrap();
        let (mut paired, mut answered) = (false, 0);
        while !(paired && answered == 2) {
            match events
                .recv_timeout(Duration::from_secs(10))
                .expect("an event")
            {
                Ev::Net(NetEvent::Paired { .. }) => paired = true,
                Ev::Saw(_, what) if what == "incoming" => answered += 1,
                _ => {}
            }
        }
        assert_eq!(stored.lock().unwrap().list.len(), 1);
        // 8 MiB of CHUNKs, more than the sockets hold while the daemon
        // reads none: what the daemon sends meanwhile still comes.
        input_tx.try_send(In::Big(16)).unwrap();
        poke_tx.send(()).unwrap();
        loop {
            match events
                .recv_timeout(Duration::from_secs(10))
                .expect("an event")
            {
                Ev::Saw(_, what) if what == "incoming" => break,
                _ => {}
            }
        }
        let written = log
            .lock()
            .unwrap()
            .lines
            .iter()
            .filter(|l| l.ends_with("written 9"))
            .count();
        assert!(written < 16, "the writes were not held up ({written})");
        drop(input_tx);
        driver.join().unwrap();
        done_tx.send(()).unwrap();
        daemon.join().unwrap();
    }

    #[cfg(feature = "tokio")]
    #[test]
    fn a_pairing_and_a_reconnect_on_tokio() {
        pair_and_reconnect(|net, inputs, events| {
            ::tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let runtime = crate::runtime::Tokio::new();
                    drive(net, &runtime, inputs, |e| {
                        let _ = events.send(e);
                    })
                    .await;
                });
        });
    }

    #[cfg(feature = "async-io")]
    #[test]
    fn a_pairing_and_a_reconnect_on_async_io() {
        pair_and_reconnect(|net, inputs, events| {
            let runtime = crate::runtime::AsyncIo::new();
            async_io::block_on(drive(net, &runtime, inputs, |e| {
                let _ = events.send(e);
            }));
        });
    }
}
