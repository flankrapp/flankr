//! The companion client (docs/design/20261022_04_COMPANION_APP_PLAN.md):
//! the client side of `flankr.companion` apart from audio and UI.
//!
//! [`Companion`] is a worker in libvoicexn's style. A `net` thread keeps a
//! connection to the daemon and runs the logic of [`client::State`], as
//! libflankr's `Client` (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md,
//! decision 13); the app
//! [`send`](Companion::send)s it [`Input`]s and [`poll`](Companion::poll)s
//! its [`Event`]s.
//!
//! Steps 1 and 2 of the plan's 18:10 EDT amendment: the logic,
//! [`FileKeyStore`], and the connection. With a paired server in the
//! [`KeyStore`], the client reconnects to it over flankr link (`IK`, with
//! `hello` and its `session_id` in the handshake); without one, it uses the
//! daemon's Unix socket. [`Input::Pair`] pairs from the pairing URL, the
//! bare `flankr1…` string or the QR code's `data:` URL: the client sends
//! the daemon a pairing request and shows the six pairing words as
//! [`Event::PairingWords`] for the owner to compare with `flankr pair`'s
//! and confirm there, or, as a fallback, its device code to paste into
//! `flankr pair`; it adds the remote once the server knows its key (plan
//! 20261028_01, the 14:37 EDT amendment). The phone keeps several paired
//! remotes ([`Remotes`]), connects to the active one, and removes one with
//! [`Input::RemoveRemote`] (plan 20261028_01). `examples/text.rs` drives it
//! from typed lines.

pub mod activity;
pub mod blob;
pub mod client;
pub mod cross;
pub mod keys;
pub mod policy;
pub mod remote_state;
pub mod scan;
mod session;
pub mod terminal;
pub mod view;
pub mod wire;

use std::path::PathBuf;
use std::time::Duration;

use libflankr::{Client, ClientConfig};

pub use blob::{Attachment, PREVIEW_CACHE_MAX, PreviewCache};
pub use client::{
    CACHED_VIEWS, DICTATION_SILENCE, DRAWER_LIST_INTERVAL, DeviceCodeFallback, Dictation,
    DictationPhase, Event, Input, Pressure, PromptMode, Settings, Speaker, SpeechOf, Suggestion,
};
pub use cross::{SessionCard, SessionCardKind, is_terminal_only};
pub use keys::{
    FileKeyStore, KeyStore, LEGACY_KEY_NAME, MAX_REMOTES, NICKNAME_MAX, RemoteId, RemoteInfo,
    Remotes, ServerRecord, base_hostname, fingerprint_hex,
};
// The connections' own, now libflankr's (the plan's decision 12).
pub use libflankr::client::{default_device_name, default_socket_path, device_name_from};
pub use libflankr::net::{
    Backoff, CHECK_TIMEOUT, PAIRING_RETRY, PAIRING_WINDOW, RESULT_GRACE, REVOKE_TIMEOUT,
};
pub use remote_state::{LastSession, RemoteState};
pub use terminal::{TerminalStatus, Terminals, key_batches};
// What the app draws and reads of a terminal.
pub use libflankr_proto::common::{
    MouseButton, TerminalClosedReason, TerminalMouseKind, TerminalSource,
};
pub use libflankr_term::{Cursor, Grid, RowSpan, Screen};
pub use view::{
    AgentCard, Bookend, CardKind, KEPT_BYTES, KEPT_SECTIONS, KeptView, Shows, ViewSection,
};

/// How the client runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionConfig {
    /// The name the client gives in `hello`.
    pub client: String,
    /// The name the device asks to be paired as, in its device code: 1 to
    /// 32 ASCII letters, digits, `-`, `_` or `.`. The user may change it.
    pub device_name: String,
    /// The TTS voice, for the front end.
    pub voice: Option<String>,
    /// The daemon's socket, used while no server is paired.
    pub socket: PathBuf,
    /// The first delay before reconnecting, doubled after each failure.
    pub backoff_initial: Duration,
    /// The longest delay before reconnecting.
    pub backoff_max: Duration,
    /// The silence after which a dictated message is submitted (plan
    /// 20261023_02, the 01:57 EDT amendment). Shorter than
    /// [`DICTATION_SILENCE`] is raised to it.
    pub dictation_silence: Duration,
    /// The app's data directory, where each remote's state lives in
    /// `remotes/<id>/state.redb` ([`RemoteState`]; plan 20261028_01,
    /// decision 14). `None`: no state is kept.
    pub data_dir: Option<PathBuf>,
    /// How long the device-code fallback waits for its code to be added
    /// ([`PAIRING_WINDOW`]; shorter in tests).
    pub pairing_window: Duration,
    /// The app's cache directory (libmorph's `cache_dir()`): files and
    /// `git` output fetched over the link are kept in its
    /// `libmobile-share/` ([`PreviewCache`]; plan 20261028_05, decision
    /// 6.4). `None`: `data_dir`'s `cache/`, else the system's temp folder.
    /// Added in 0.5.4.
    pub cache_dir: Option<PathBuf>,
    /// Whether a pairing link's loopback addresses (127.0.0.0/8, `::1`,
    /// `localhost`) can reach its daemon: `true` (the default) where the
    /// client may run beside its daemon, `false` on a phone, where they
    /// name the phone itself. With `false` they are dropped from every
    /// link, and a link with only loopback addresses gives
    /// [`Event::PairLocalOnly`] without connecting (plan 20261028_01, the
    /// 2026-11-03 00:07 EST amendment, item 1). Added in 0.8.1.
    pub loopback_pairing: bool,
}

impl CompanionConfig {
    /// The defaults: the daemon's default socket, backoff of 1, 2, 4 …
    /// 30 s, and [`default_device_name`].
    pub fn new(client: impl Into<String>) -> Self {
        CompanionConfig {
            client: client.into(),
            device_name: default_device_name(),
            voice: None,
            socket: default_socket_path(),
            backoff_initial: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            dictation_silence: DICTATION_SILENCE,
            data_dir: None,
            pairing_window: PAIRING_WINDOW,
            cache_dir: None,
            loopback_pairing: true,
        }
    }

    /// libflankr's part: all but [`voice`](Self::voice) and
    /// [`dictation_silence`](Self::dictation_silence).
    fn client_config(&self) -> ClientConfig {
        ClientConfig {
            client: self.client.clone(),
            device_name: self.device_name.clone(),
            socket: self.socket.clone(),
            backoff_initial: self.backoff_initial,
            backoff_max: self.backoff_max,
            data_dir: self.data_dir.clone(),
            pairing_window: self.pairing_window,
            cache_dir: self.cache_dir.clone(),
            loopback_pairing: self.loopback_pairing,
        }
    }
}

/// The client: the `net` thread and its two channels. Dropping it stops
/// the thread.
pub struct Companion {
    /// The `net` thread, with each link's [`client::State`] as its
    /// session.
    client: Client<client::State>,
}

impl Companion {
    /// Starts the `net` thread, which connects at once and keeps
    /// reconnecting.
    pub fn spawn(config: CompanionConfig, keys: Box<dyn KeyStore>) -> Self {
        Self::spawn_tapped(config, keys, |_, _| {})
    }

    /// As [`spawn`](Self::spawn), with `tap` called on the `net` thread with
    /// each event, and the bytes over the link so far
    /// ([`link_bytes`](Self::link_bytes)), just before the event is queued
    /// for [`poll`](Self::poll). It sees the events while the app's own loop
    /// does not run, such as an Android app in the background with a
    /// foreground service (plan 20261024_02, the notification's content and
    /// alerts). It must be quick: the link waits on it.
    pub fn spawn_tapped(
        config: CompanionConfig,
        keys: Box<dyn KeyStore>,
        tap: impl Fn(&Event, u64) + Send + 'static,
    ) -> Self {
        let client =
            Client::spawn_tapped(config.client_config(), config.dictation_silence, keys, tap);
        Companion { client }
    }

    /// The terminals (plan 20261027_07, step 4): read from any thread.
    /// Whether the daemon offers them ([`Terminals::supported`]), each
    /// session's [`Screen`] and [`TerminalStatus`], and a change counter
    /// ([`Terminals::changes`]) to redraw on. The `net` thread writes them;
    /// each read takes a short lock.
    pub fn terminals(&self) -> &Terminals {
        self.client.terminals()
    }

    /// Opens the session's terminal ([`Input::TerminalOpen`]): frames
    /// follow, each acknowledged as it is shown.
    pub fn terminal_open(&self, session: &str, cols_hint: Option<u16>, rows_hint: Option<u16>) {
        self.send(Input::TerminalOpen {
            session: session.to_string(),
            cols_hint,
            rows_hint,
        });
    }

    /// Closes the session's terminal ([`Input::TerminalClose`]).
    pub fn terminal_close(&self, session: &str) {
        self.send(Input::TerminalClose(session.to_string()));
    }

    /// Arms keyboard input on the session's terminal
    /// ([`Input::TerminalArm`]); [`TerminalStatus::armed_for`] is set once
    /// the daemon answers, and stays until the terminal is closed.
    pub fn terminal_arm_input(&self, session: &str) {
        self.send(Input::TerminalArm(session.to_string()));
    }

    /// Sends keys into the session's terminal ([`Input::TerminalKeys`]),
    /// arming it first when it takes typing and is not armed.
    pub fn terminal_send_keys(&self, session: &str, keys: &str) {
        self.send(Input::TerminalKeys {
            session: session.to_string(),
            keys: keys.to_string(),
        });
    }

    /// Scrolls the session's armed terminal by `lines`, as a mouse wheel
    /// does: positive back into the scrollback ([`Input::TerminalScroll`]).
    /// Scrolls asked for while one is in flight are summed;
    /// [`TerminalStatus::scroll_offset`] says where the pane is once the
    /// daemon answers.
    pub fn terminal_scroll(&self, session: &str, lines: i32) {
        if lines != 0 {
            self.send(Input::TerminalScroll {
                session: session.to_string(),
                lines,
            });
        }
    }

    /// The columns and rows that fit the phone's terminal area now, keyboard
    /// included ([`Input::TerminalResize`]; plan 20261027_08, the 23:24 EDT
    /// amendment). Call it whenever the fit changes; the same size twice
    /// sends nothing, one `terminal.resize` is in flight at a time and the
    /// newest fit wins. A reopen after a reconnect asks for this fit.
    pub fn terminal_resize(&self, session: &str, cols: u16, rows: u16) {
        self.send(Input::TerminalResize {
            session: session.to_string(),
            cols,
            rows,
        });
    }

    /// A mouse event at pane-local cell `col`, `row` of the session's armed
    /// terminal ([`Input::TerminalMouse`]), for a TUI that reports the mouse
    /// ([`Cursor::mouse_reporting`]) on a daemon that serves it
    /// ([`Terminals::mouse_allowed`]). Refused here unless armed.
    pub fn terminal_mouse(
        &self,
        session: &str,
        kind: TerminalMouseKind,
        col: u16,
        row: u16,
        modifiers: u8,
    ) {
        self.send(Input::TerminalMouse {
            session: session.to_string(),
            kind,
            col,
            row,
            modifiers,
        });
    }

    /// A tap on `row` of the session's terminal while a choice question is
    /// open for it ([`Input::TerminalChoiceTap`], plan 20261103_01 decision
    /// 5.2): the daemon picks the option on that row by the agent's keys,
    /// arming the terminal first.
    pub fn terminal_choice_tap(&self, session: &str, row: u16) {
        self.send(Input::TerminalChoiceTap {
            session: session.to_string(),
            row,
        });
    }

    /// The bytes sent to and received from the daemon since the client
    /// started, over every connection: each socket line with its newline,
    /// each link message's plaintext (CHANGES.md, 2026-10-24 12:59 EDT,
    /// item 3, "n MB this session").
    pub fn link_bytes(&self) -> u64 {
        self.client.link_bytes()
    }

    pub fn send(&self, input: Input) {
        self.client.send(input);
    }

    /// The events so far, without waiting.
    pub fn poll(&self) -> impl Iterator<Item = Event> + '_ {
        self.client.poll()
    }

    /// Waits up to `timeout` for the next event.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<Event> {
        self.client.wait_timeout(timeout)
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

    #[test]
    fn backoff_doubles_to_30_s_and_resets() {
        let mut b = Backoff::new(Duration::from_secs(1), Duration::from_secs(30));
        let secs: Vec<u64> = (0..7).map(|_| b.next_delay().as_secs()).collect();
        assert_eq!(secs, vec![1, 2, 4, 8, 16, 30, 30]);
        b.reset();
        assert_eq!(b.next_delay(), Duration::from_secs(1));
    }
}
