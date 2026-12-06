//! A client on a thread of its own (the `thread` feature;
//! docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, decision 12 and
//! the 2026-12-05 19:11 EST amendment, item 3): [`Client`] runs [`Net`]
//! through [`drive`] on a current-thread tokio runtime on a thread named
//! `net`; the app [`send`](Client::send)s it inputs and
//! [`poll`](Client::poll)s its events.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::drive::drive;
use crate::keys::KeyStore;
use crate::net::{Net, NetConfig, NetEvent, PAIRING_WINDOW, Session};
use crate::runtime::Tokio;
use crate::terminal::Terminals;

/// How a [`Client`] runs: [`NetConfig`], made with the defaults by
/// [`NetConfig::new`].
pub type ClientConfig = NetConfig;

impl NetConfig {
    /// The defaults: the daemon's default socket, backoff of 1, 2, 4 …
    /// 30 s, [`default_device_name`], the [`PAIRING_WINDOW`], no data or
    /// cache directory, and loopback addresses kept in pairing links.
    pub fn new(client: impl Into<String>) -> NetConfig {
        NetConfig {
            client: client.into(),
            device_name: default_device_name(),
            socket: default_socket_path(),
            backoff_initial: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            data_dir: None,
            pairing_window: PAIRING_WINDOW,
            cache_dir: None,
            loopback_pairing: true,
        }
    }
}

/// The machine's hostname as a device name (see [`device_name_from`]), or
/// `companion`.
pub fn default_device_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: gethostname writes at most `buf.len()` bytes into `buf`,
    // which is valid and owned.
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0;
    let host = if ok {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).into_owned()
    } else {
        String::new()
    };
    device_name_from(&host).unwrap_or_else(|| "companion".to_string())
}

/// A device name from a hostname: its first label, lowercased, with any
/// character but ASCII letters, digits, `-` and `_` dropped, cut to 32
/// bytes. `None` if nothing is left.
pub fn device_name_from(host: &str) -> Option<String> {
    let label = host.trim().split('.').next().unwrap_or("");
    let name: String = label
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(libflankr_proto::link::DEVICE_NAME_MAX)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// `~/.config/flankr/flankr.sock`, where `flankr serve` listens by default.
pub fn default_socket_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("flankr")
        .join("flankr.sock")
}

/// The client: the `net` thread and its two channels. Dropping it stops
/// the thread.
pub struct Client<S: Session> {
    inputs: async_channel::Sender<S::Input>,
    events: mpsc::Receiver<S::Event>,
    /// The `net` thread's count of bytes over the connections.
    bytes: Arc<AtomicU64>,
    /// The terminals the session in front keeps.
    terminals: Arc<Terminals>,
}

impl<S: Session> Client<S> {
    /// Starts the `net` thread, which connects at once and keeps
    /// reconnecting. Each link's session is made with `session`.
    pub fn spawn(config: ClientConfig, session: S::Config, keys: Box<dyn KeyStore>) -> Self {
        Self::spawn_tapped(config, session, keys, |_, _| {})
    }

    /// As [`spawn`](Self::spawn), with `tap` called on the `net` thread with
    /// each event, and the bytes over the connections so far
    /// ([`link_bytes`](Self::link_bytes)), just before the event is queued
    /// for [`poll`](Self::poll). It sees the events while the app's own loop
    /// does not run, such as an Android app in the background with a
    /// foreground service. It must be quick: the connections wait on it.
    pub fn spawn_tapped(
        config: ClientConfig,
        session: S::Config,
        keys: Box<dyn KeyStore>,
        tap: impl Fn(&S::Event, u64) + Send + 'static,
    ) -> Self {
        let (inputs, inputs_rx) = async_channel::unbounded();
        let (events_tx, events) = mpsc::channel();
        let net = Net::<S>::new(config, session, keys);
        let bytes = net.byte_counter();
        let terminals = Arc::clone(net.terminals());
        let counted = Arc::clone(&bytes);
        thread::Builder::new()
            .name("net".into())
            .spawn(move || run(net, inputs_rx, events_tx, counted, tap))
            .expect("spawning the net thread");
        Client {
            inputs,
            events,
            bytes,
            terminals,
        }
    }

    /// Gives `input` to the `net` thread, which routes it by
    /// [`Session::route`].
    pub fn send(&self, input: S::Input) {
        // The thread only exits once this sender is dropped.
        let _ = self.inputs.try_send(input);
    }

    /// The events so far, without waiting.
    pub fn poll(&self) -> impl Iterator<Item = S::Event> + '_ {
        self.events.try_iter()
    }

    /// Waits up to `timeout` for the next event.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<S::Event> {
        self.events.recv_timeout(timeout).ok()
    }

    /// The bytes sent to and received from the daemons since the client
    /// started, over every connection ([`Net::link_bytes`]).
    pub fn link_bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// The terminals, read from any thread: the `net` thread writes them;
    /// each read takes a short lock.
    pub fn terminals(&self) -> &Terminals {
        &self.terminals
    }
}

/// The `net` thread: `net` driven on a current-thread tokio runtime until
/// the app drops its [`Client`].
fn run<S: Session>(
    net: Net<S>,
    inputs: async_channel::Receiver<S::Input>,
    events: mpsc::Sender<S::Event>,
    bytes: Arc<AtomicU64>,
    tap: impl Fn(&S::Event, u64),
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            let _ = events.send(S::Event::from(NetEvent::Error(format!(
                "starting the net runtime: {e}"
            ))));
            return;
        }
    };
    // A panic here ends the thread, and with it every link: the app's
    // inputs go nowhere from then on. It is logged, as Android drops
    // stderr (the owner's report of 2026-10-30 15:12 EDT).
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.block_on(async {
            let tokio = Tokio::new();
            drive(net, &tokio, inputs, |event| {
                tap(&event, bytes.load(Ordering::Relaxed));
                let _ = events.send(event);
            })
            .await;
        });
    }));
    match run {
        Ok(()) => log::info!("net: the thread ended (the app dropped its client)"),
        Err(panic) => {
            let why = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic with no message".to_string());
            log::error!("net: the thread panicked and ended: {why}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use libflankr_proto::link::DeviceCode;

    #[test]
    fn device_names_come_from_the_hostname() {
        assert_eq!(device_name_from("M4.local").as_deref(), Some("m4"));
        assert_eq!(
            device_name_from("Tim's MacBook Pro.local").as_deref(),
            Some("timsmacbookpro")
        );
        assert_eq!(device_name_from(&"x".repeat(40)).unwrap().len(), 32);
        assert_eq!(device_name_from(""), None);
        assert_eq!(device_name_from("..."), None);
        assert!(DeviceCode::valid_name(&default_device_name()));
    }
}
