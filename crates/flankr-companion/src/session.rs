//! [`State`] as libflankr's [`Session`], and [`Event`] from its
//! [`NetEvent`]s: what lets [`Companion`](crate::Companion) run on
//! libflankr's `Client` (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md,
//! decision 13, and the 2026-12-05 19:11 EST amendment, item 4).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use libflankr::net::{NetEvent, NetInput, Route, Session};
use libflankr::remote_state::RemoteStore;
use libflankr_proto::Incoming;
use libflankr_proto::common::AgentInfo;

use crate::client::{Event, Input, Output, State, plugin_refusal};
use crate::keys::RemoteId;
use crate::remote_state::VIEW;
use crate::terminal::Terminals;
use crate::view::KeptView;

impl From<NetEvent> for Event {
    fn from(event: NetEvent) -> Event {
        match event {
            NetEvent::PairingWords {
                server,
                address,
                words,
                fingerprint,
                fingerprint_hex,
                expires_in_secs,
                fallback,
            } => Event::PairingWords {
                server,
                address,
                words,
                fingerprint,
                fingerprint_hex,
                expires_in_secs,
                fallback,
            },
            NetEvent::Paired { name } => Event::Paired { name },
            NetEvent::PairFailed(why) => Event::PairFailed(why),
            NetEvent::PairLocalOnly { server } => Event::PairLocalOnly { server },
            NetEvent::PairUnreachable { server, addresses } => {
                Event::PairUnreachable { server, addresses }
            }
            NetEvent::Unpaired { daemon } => Event::Unpaired { daemon },
            NetEvent::Remotes(rows) => Event::Remotes(rows),
            NetEvent::RemoteRemoved { id, name, daemon } => {
                Event::RemoteRemoved { id, name, daemon }
            }
            NetEvent::RemoteUpdated { id, name } => Event::RemoteUpdated { id, name },
            NetEvent::Error(why) => Event::Error(why),
        }
    }
}

/// Each link's [`State`] is made with the silence after which a dictated
/// message is submitted ([`CompanionConfig::dictation_silence`](crate::CompanionConfig::dictation_silence)).
impl Session for State {
    type Input = Input;
    type Event = Event;
    type Config = Duration;

    fn new(
        client: &str,
        dictation_silence: &Duration,
        terminals: Arc<Terminals>,
        preview_cache: PathBuf,
    ) -> State {
        let mut state = State::with_terminals(client.to_string(), terminals);
        state.set_dictation_silence(*dictation_silence);
        state.set_preview_cache(preview_cache);
        state
    }

    /// As the `net` thread's `on_input` gave them (decision 13).
    fn route(input: Input) -> Route<Input> {
        match input {
            Input::Pair(text) => Route::Net(NetInput::Pair(text)),
            Input::CancelPairing => Route::Net(NetInput::CancelPairing),
            Input::Unpair => Route::Net(NetInput::Unpair),
            Input::RemoveRemote(id) => Route::Net(NetInput::RemoveRemote(id)),
            Input::SetNickname { id, nickname } => {
                Route::Net(NetInput::SetNickname { id, nickname })
            }
            Input::SetCollapsedWorkspaces { id, workspaces } => {
                Route::Net(NetInput::SetCollapsedWorkspaces { id, workspaces })
            }
            Input::SwitchRemote(id) => Route::Net(NetInput::SwitchRemote(id)),
            Input::Background(on) => Route::Net(NetInput::Background(on)),
            Input::ToRemote { remote, input } => Route::Remote(remote, *input),
            input @ Input::Settings(_) => Route::AllKept("settings", input),
            input @ (Input::Speaking(_)
            | Input::Listening(_)
            | Input::Memory(_)
            | Input::ClearCache) => Route::All(input),
            input @ Input::DrawerShown(_) => Route::ActiveKept("drawer", input),
            input => Route::Active(input),
        }
    }

    fn refuse_inactive(input: &Input) -> Option<Vec<Event>> {
        plugin_refusal(input)
    }

    fn in_background(remote: RemoteId, event: Event) -> Event {
        Event::Background {
            remote,
            event: Box::new(event),
        }
    }

    fn input(&mut self, input: Input) -> Vec<Output> {
        State::input(self, input)
    }

    fn tick(&mut self, now: Duration) -> Vec<Output> {
        State::input(self, Input::Tick(now))
    }

    fn wall_clock(&mut self) {
        self.set_local_time(local_now());
    }

    fn background(&mut self, on: bool) -> Vec<Output> {
        State::input(self, Input::Background(on))
    }

    fn remove(&mut self, id: RemoteId) -> Vec<Output> {
        State::input(self, Input::RemoveRemote(id))
    }

    fn connected(&mut self) -> Vec<Output> {
        State::connected(self)
    }

    fn disconnected(&mut self, retry_in_ms: u32) -> Vec<Output> {
        State::disconnected(self, retry_in_ms)
    }

    fn incoming(&mut self, message: Incoming) -> Vec<Output> {
        State::incoming(self, message)
    }

    fn terminal_frame(&mut self, frame: &[u8]) -> Vec<Output> {
        State::terminal_frame(self, frame)
    }

    fn binary(&mut self, bytes: &[u8]) -> Vec<Output> {
        State::binary(self, bytes)
    }

    fn binary_written(&mut self, transfer: u32) -> Vec<Output> {
        State::binary_written(self, transfer)
    }

    fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)> {
        State::take_binary(self)
    }

    fn terminals(&self) -> &Arc<Terminals> {
        State::terminals(self)
    }

    fn trade_terminals(&mut self, other: &mut State) {
        State::trade_terminals(self, other)
    }

    fn online(&self) -> bool {
        State::online(self)
    }

    fn session_id(&self) -> Option<&str> {
        State::session_id(self)
    }

    fn set_session_id(&mut self, session_id: Option<String>) {
        State::set_session_id(self, session_id)
    }

    fn replay(&self) -> Vec<Event> {
        State::replay(self)
    }

    fn leave_foreground(&mut self) -> Vec<Output> {
        State::leave_foreground(self)
    }

    fn restore_agents(&mut self, agents: Vec<AgentInfo>) -> Vec<Output> {
        State::restore_agents(self, agents)
    }

    fn take_new_list(&mut self) -> Option<Vec<AgentInfo>> {
        State::take_new_list(self)
    }

    fn lists(&self, pane_id: &str) -> bool {
        State::lists(self, pane_id)
    }

    /// The last session's view, shown at once when it is opened (plan
    /// 20261023_03, the 2026-10-30 15:20 EDT amendment).
    fn restore_view(&mut self, store: &RemoteStore) -> Option<Vec<Output>> {
        match store.get::<KeptView>(VIEW, VIEW) {
            Ok(view) => view.map(|view| State::restore_view(self, view)),
            Err(e) => {
                log::warn!("state: reading the kept view: {e}");
                None
            }
        }
    }

    /// The agent view, once it is to be kept, dated `unix`.
    fn keep_view(&mut self, store: Option<&RemoteStore>, unix: u64) {
        let Some(mut view) = self.take_kept_view() else {
            return;
        };
        view.set_kept_at(unix);
        if let Some(r) = store {
            match r.set(VIEW, VIEW, &view) {
                Ok(()) => log::info!("state: the view kept, {} section(s)", view.sections()),
                Err(e) => log::warn!("state: keeping the view: {e}"),
            }
        }
    }

    fn take_last_session(&mut self) -> Option<Option<String>> {
        State::take_last_session(self)
    }
}

/// The phone's local time of day, as `flankr_speech` reads it.
fn local_now() -> flankr_speech::LocalTime {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let now = secs as libc::time_t;
    // SAFETY: localtime_r writes only into `tm`, which is a valid, owned
    // value; `now` is a valid time_t.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
        // UTC, then.
        let seconds = secs % 86_400;
        return flankr_speech::LocalTime {
            hour: (seconds / 3600) as u8,
            minute: (seconds / 60 % 60) as u8,
            second: (seconds % 60) as u8,
            utc_offset_minutes: 0,
        };
    }
    flankr_speech::LocalTime {
        hour: tm.tm_hour as u8,
        minute: tm.tm_min as u8,
        second: tm.tm_sec as u8,
        utc_offset_minutes: (tm.tm_gmtoff / 60) as i16,
    }
}
