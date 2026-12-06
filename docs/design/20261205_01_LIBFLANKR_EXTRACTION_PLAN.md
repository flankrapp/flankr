---
title: Extracting libflankr, a client library any flankr client can use, from flankr-companion
date: 2026-12-05
status: In implementation
covers:
  - "A new crate in this repository, crates/libflankr (package
    `libflankr`, 0.1.0), consumable as a git dependency: the client side
    of flankr that is not about voice or the phone's screens"
  - "What moves from flankr-companion: the net thread (connections,
    reconnect and backoff, pairing, several remotes), the key store and
    remotes list, the pairing input reader, the per-remote redb store,
    the terminal and binary-transfer client halves, and the
    connection-level part of client::State (request ids and replies,
    hello and capabilities, pings, plugin calls, terminal requests)"
  - "What stays in flankr-companion: turns, speech, dictation,
    confirmations, the agent view, other sessions' cards, the drawer's
    activity rule, the policy plugin's types, Settings, and the
    Companion worker, now a wrapper over libflankr's client"
  - "A `Session` trait that libflankr's net thread drives, so a client
    other than the companion brings its own logic"
  - "flankr-companion's public API unchanged through re-exports and
    wrappers, inside its held 0.8.x series; the wire, the daemon and the
    app unchanged"
  - "Not covered: the projects list, the files and symbols plugins, or
    any change to the plugin protocol (a later plan); LSP remoting, held
    until libhardline's link-protocol plan; a stdio bridge for clients
    not written in Rust; a role per paired device; any change to
    libflankr_proto, libflankr_term or libflankr_blob"
sources:
  - "The owner, 2026-12-04 and 2026-12-05, in discussion: \"how can we split the protocol out built on libhardline? I'd like to support more types of clients such as an editor with tree view, separate from the current flankr app\"; \"could we use the extension protocol instead? ... a toml file with project directories could work as well adding to the ones discovered via herdr. it would also support lsp remoting and a local symbol index in addition to the file tree\"; \"why not just libflankr, and built as a consumable crate in the repository?\"; \"should we finish the libhardline migration first?\"; \"yes, hold off on lsp until the hardline link protocol\""
  - crates/flankr-companion at 0.8.16 (flankr 5d9f7c5), read 2026-12-05: lib.rs, client.rs (State, Sent, Output, Input, Event), net.rs, keys.rs, scan.rs, remote_state.rs, terminal.rs, blob.rs
  - docs/design/20261119_02_LIBHARDLINE_EXTRACTION_PLAN.md (Implemented; libhardline 0.1.0 at cf596d5, which libflankr pins too)
related:
  - docs/design/20261022_04_COMPANION_APP_PLAN.md (the companion client this splits)
  - docs/design/20261028_01_MULTIPLE_REMOTES_PLAN.md (remotes and the per-remote state.redb, which move)
  - docs/design/20261027_07_TERMINAL_MODE_PLAN.md and docs/design/20261028_05_BINARY_FILES_PLAN.md (the terminal and transfer client halves, which move)
  - docs/design/20261028_04_PLUGINS_PLAN.md (In implementation; the plugin calls libflankr carries, unchanged here)
  - "A later plan, not yet written: the projects list (herdr's panes plus a projects.toml), and the files and symbols plugins with their typed clients in libflankr"
  - "A later plan in ~/src/libhardline, not yet written: the link protocol (channels, Hello versioning), on which LSP remoting waits"
---

# Extracting libflankr

## 1. Why

An editor with a tree view, or any other client that is not the phone
app, needs to pair with a flankr daemon, keep a connection to it, call
its methods and plugins, and open terminals and transfers. All of that
exists today, but only inside `flankr-companion`, mixed with the voice
turns, dictation, speech and the agent view in one 14,500-line
`client.rs`. libhardline already holds the transport under it (plan
20261119_02). What is missing is flankr's own client layer as a library.

This plan moves that layer into `crates/libflankr` without changing
what it does. Nothing on the wire changes, the daemon is not touched,
and the app looks and behaves the same.

## 2. What is there now

`flankr-companion` 0.8.16 has these modules:

| Module | Lines | What it is | Depends on in the crate |
| --- | --- | --- | --- |
| `net` | 2,500 | The `net` thread: one tokio current-thread runtime, connections to every remote, backoff, pairing, probing, revoking | `client::State`, `keys`, `remote_state`, `scan`, `terminal` |
| `client` | 14,510 | `State`, `Input`, `Event`, `Output`, `Sent`, and all turn, view, speech and dictation logic | everything |
| `keys` | 802 | `KeyStore`, `FileKeyStore`, `Remotes`, `RemoteId`, `RemoteInfo`, `ServerRecord` | `remote_state::LastSession` |
| `scan` | 296 | Reading a pairing URL, a bare `flankr1…` string or a QR code's data URL | nothing |
| `remote_state` | 725 | `RemoteState`: each remote's `state.redb` and `sessions.redb`, every table `&str → &str` (JSON text) | `view::KeptView`, `keys` |
| `terminal` | 1,623 | `Terminals`, `TerminalStatus`, `key_batches` | nothing (a doc link to `State`) |
| `blob` | 1,389 | `Blobs` (the transfer state machines), `Attachment`, `PreviewCache` | `client::{Event, Output}` |
| `view`, `cross`, `activity`, `policy` | 3,000 | The agent view, other sessions' cards, the drawer's rule, the policy plugin's types | `client`, `cross` |
| `wire` | 5 | `pub use libflankr_proto::companion::*` | nothing |

`State` is already sans-IO: `net` feeds it `connected()`,
`disconnected()`, `incoming(message)`, `input(Input)`,
`terminal_frame(…)` and `binary(…)`, and acts on the `Output`s it
returns. Its request bookkeeping is the private enum `Sent`, one variant
per kind of request; `Hello`, `Ping`, `PluginCall`, `PluginSetEnabled`,
`Options` and the `Terminal*` variants are about the connection, the
rest about turns and views.

The app (`apps/companion`) and `flankr-audio` use the crate's root
re-exports and the `scan`, `cross`, `policy`, `blob`, `activity`,
`view` and `wire` modules.

## 3. Decisions

1. **One crate, in this repository.** `crates/libflankr`, package
   `libflankr`, edition 2024, Apache-2.0, version 0.1.0, a member of the
   root workspace. Another project uses it as
   `libflankr = { git = "https://github.com/tmzt/flankr", rev = "…" }`.
   It is a library with a public API, so Critical Rule 5 versions it,
   with entries in the root `VERSIONS.md` and tags `libflankr-v<version>`,
   as the other crates here are tagged.
2. **It re-exports the crates a client needs**, under their own names:
   `pub use libflankr_proto; pub use libflankr_term; pub use libflankr_blob;`
   and `pub use libhardline;`. A client depends on `libflankr` alone. The
   three flankr crates stay separate: the daemon and `libherdr_term` use
   `libflankr_proto` without client code, and `libflankr_proto` stays
   serde-only.
3. **Dependencies**, at the versions flankr-companion uses today:
   `libflankr_proto` (feature `link`), `libflankr_term`, `libflankr_blob`,
   `libhardline` at rev `cf596d5` with `tokio` and `files`, `tokio`
   (`rt`, `net`, `time`, `sync`, `io-util`, `macros`), `redb = "=4.4.0"`,
   `png`, `rqrr`, `base64`, `libc`, `log`, `serde`, `serde_json`. Not
   `flankr-speech`, which stays with the companion.
4. **The runtime stays tokio.** libhardline is the sans-IO layer; the
   client's logic is already sans-IO in `State`, and its driver is
   tokio. Rewriting the driver as sans-IO would be a redesign this plan
   does not make.
5. **libflankr speaks `flankr.companion` version 1.** The daemon serves
   only `flankr.harness` and `flankr.companion`, and plugins are on the
   companion protocol. A client says what it is in `hello`'s `client`
   label. A protocol or role for clients that do not talk is a later
   plan's question.
6. **flankr-companion's public API does not change.** Every public path
   it has today still names the same item, by a `pub use` of the moved
   item or by a wrapper with the same methods where the moved item had
   to become generic. Its version goes to 0.8.17 at the end (step 9),
   a patch under the Held versions table, with a `VERSIONS.md` entry
   that lists no API change and says where the code went. If a step
   finds a public item that cannot keep its exact signature, it stops
   and is raised with the owner (Held versions: "A change that would
   break a public API is raised with the owner before it lands").
7. **The modules that move whole**, with their tests: `scan`,
   `terminal`, `keys` (with `LastSession` from `remote_state`, which
   `RemoteInfo` holds). Each moves to a module of the same name in
   libflankr.
8. **`remote_state` moves as a store without the view.** libflankr's
   `remote_state::RemoteStore` keeps today's files, tables, keys,
   schema number (`STATE_SCHEMA = 1`) and the `adopt_sessions` and
   `sweep` rules, so an existing `state.redb` opens unchanged. The tables
   it knows are `meta`, `agents`, `last_session` and `drawer`; any
   other table is reached by name as JSON:

   ```rust
   impl RemoteStore {
       pub fn get<T: serde::de::DeserializeOwned>(&self, table: &str, key: &str)
           -> Result<Option<T>, String>;
       pub fn set<T: serde::Serialize>(&self, table: &str, key: &str, value: &T)
           -> Result<(), String>;
       pub fn delete(&self, table: &str, key: &str) -> Result<(), String>;
   }
   ```

   flankr-companion's `RemoteState` becomes a struct wrapping a
   `RemoteStore`, with the same public methods; `view()` and
   `set_view()` read and write `KeptView` in the `view` table through
   `get` and `set`. The editor's symbol cache will use a table of its
   own the same way.
9. **`blob` moves with its own events.** `Blobs` stops returning the
   companion's `Event` and `Output`. It returns
   `libflankr::blob::BlobOutput`:

   ```rust
   pub enum BlobOutput {
       Started { transfer: u32, name: String, bytes: u64 },
       Progress { transfer: u32, done: u64 },
       ImageReady { /* the fields of Event::ImageReady today */ },
       FileReady { /* the fields of Event::FileReady today */ },
       Failed { transfer: u32, reason: String },
       Attachments(Vec<Attachment>),
       Send(libflankr_proto::Request),
   }
   ```

   The fields of each variant are exactly those of the matching `Event`
   variant today. flankr-companion maps each to its `Event` or
   `Output`, one for one. `Attachment`, `PreviewCache`, `token` and the
   constants move unchanged.
10. **`Output` becomes generic.** libflankr has

    ```rust
    pub enum Output<E> {
        Event(E),
        Send(libflankr_proto::Request),
        Close(String),
        Remove { id: RemoteId, daemon: bool },
        Reconnect,
        Notify(libflankr_proto::Notification),
    }
    ```

    and `flankr_companion::client::Output` becomes
    `pub type Output = libflankr::Output<Event>;`. Its variants are the
    same, and `Output::Event(…)` and matches on it keep compiling through
    the alias.
11. **`Core`: the connection's state.** The part of `State` that every
    client needs moves to `libflankr::core::Core<T>`, where `T` is the
    client's own request tag:

    ```rust
    pub struct Core<T> { /* see below */ }

    pub enum Routed<T> {
        /// Handled here; these are for the client.
        Handled(Vec<CoreEvent>),
        /// A reply to one of the client's own requests.
        Reply { tag: T, result: Result<serde_json::Value, ErrorObject> },
        /// A notification Core does not handle.
        Notification(libflankr_proto::Notification),
    }

    pub enum CoreEvent {
        Hello(Box<libflankr_proto::companion::HelloResult>),
        Capabilities(libflankr_proto::companion::ServerCapabilities),
        Plugins(Vec<PluginInfo>),
        PluginResult(PluginResult),
        PluginNotify(PluginNotify),
        Blob(BlobOutput),
        Terminal(TerminalEvent),
        PingLost,
    }

    impl<T> Core<T> {
        pub fn new(client: impl Into<String>, terminals: Arc<Terminals>) -> Self;
        pub fn hello_request(&mut self, session_id: Option<&str>) -> Request;
        pub fn request(&mut self, method: &str, params: impl serde::Serialize, tag: T) -> Request;
        pub fn incoming(&mut self, message: Incoming) -> Routed<T>;
        pub fn connected(&mut self, now: Duration) -> Vec<Request>;
        pub fn disconnected(&mut self);
        pub fn tick(&mut self, now: Duration, background: bool) -> Vec<Request>;
        pub fn plugin_call(&mut self, ns: &str, method: &str, params: serde_json::Value,
            session: Option<&str>) -> Result<Request, String>;
        pub fn plugin_set_enabled(&mut self, ns: &str, enabled: bool) -> Request;
        pub fn plugins(&self) -> &[PluginInfo];
        pub fn capabilities(&self) -> &Capabilities;
        pub fn terminals(&self) -> &Arc<Terminals>;
        pub fn blobs(&mut self) -> &mut Blobs;
    }
    ```

    `Core` holds what `State` holds for these today: the `client` label,
    `next_request`, the replies awaited (`HashMap<Id, Sent<T>>`, where
    `Sent<T>` has the connection's variants and `Session(T)`), the ping
    state (`last_heard`, `ping_sent`, `ping_wait`, with `PING_IDLE`,
    `PING_IDLE_BACKGROUND`, `PING_WAIT` and `PING_WAIT_RESUME`), the
    server's name and capabilities (`llm`, `terminal`, `blob`), the
    plugins and `plugin_waiting`, `Terminals` and `Blobs`. The `terminal.*`
    requests and their replies move with it, as `TerminalEvent`s whose
    variants are the terminal `Event`s of today. `Capabilities` is
    `{ llm: LlmInfo, terminal: Option<TerminalInfo>, blob: Option<BlobInfo> }`.

    `State` keeps a `core: Core<Sent>`, where `Sent` is its own enum
    without the moved variants, and calls `core` where it handled those
    itself. The ping rule, the hello it sends, the requests it makes and
    the events it gives are the same as today.
12. **`Session` and `Client`: the net thread made generic.** libflankr's
    `net` drives any type that implements

    ```rust
    pub trait Session: Send + 'static {
        type Input: Send + 'static;
        type Event: From<NetEvent> + Send + 'static;
        fn new(client: &str, terminals: Arc<Terminals>, store: Option<&RemoteStore>) -> Self;
        fn hello_request(&mut self) -> Request;
        fn connected(&mut self) -> Vec<Output<Self::Event>>;
        fn disconnected(&mut self, retry_in_ms: u32) -> Vec<Output<Self::Event>>;
        fn incoming(&mut self, message: Incoming) -> Vec<Output<Self::Event>>;
        fn input(&mut self, input: Self::Input) -> Vec<Output<Self::Event>>;
        fn tick(&mut self, now: Duration) -> Vec<Output<Self::Event>>;
        fn terminal_frame(&mut self, frame: &[u8]) -> Vec<Output<Self::Event>>;
        fn binary(&mut self, bytes: &[u8]) -> Vec<Output<Self::Event>>;
        fn binary_written(&mut self, transfer: u32) -> Vec<Output<Self::Event>>;
        fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)>;
        fn background(&mut self, background: bool) -> Vec<Output<Self::Event>>;
    }
    ```

    The inputs and events that are the net thread's own, about remotes
    and pairing, are libflankr's:

    ```rust
    pub enum NetInput {
        Pair(String), CancelPairing, RemoveRemote(RemoteId),
        SetNickname { id: RemoteId, nickname: Option<String> },
        SetCollapsedWorkspaces { id: RemoteId, workspaces: Vec<String> },
        SwitchRemote(RemoteId), Background(bool),
    }
    pub enum NetEvent {
        PairingWords { /* as Event::PairingWords */ }, Paired { /* … */ },
        PairFailed(String), PairLocalOnly { /* … */ }, PairUnreachable { /* … */ },
        Remotes(Vec<RemoteInfo>), RemoteRemoved { /* … */ },
        RemoteUpdated { /* … */ }, Unpaired { /* … */ }, Error(String),
    }
    ```

    with the fields of the companion's inputs and events of the same
    names. `SetCollapsedWorkspaces` stays the net thread's because the
    drawer's collapsed groups are kept in the remote's `state.redb` and
    reported in `RemoteInfo`, which move here.

    Which link an input goes to is the session's to say, as `net.rs`'s
    `on_input` decides it today:

    ```rust
    pub enum Route<I> {
        /// The net thread's own.
        Net(NetInput),
        /// One remote's link.
        Remote(RemoteId, I),
        /// The active remote's link.
        Active(I),
        /// As Active, and given again to each link that becomes active
        /// later: the latest input of this key (the drawer being shown).
        ActiveKept(&'static str, I),
        /// Every link.
        All(I),
        /// As All, and given to each link made later: the latest input
        /// of this key (the settings).
        AllKept(&'static str, I),
    }
    ```

    and the trait has two more items:

    ```rust
    fn route(input: Self::Input) -> Route<Self::Input>;
    /// The events that refuse `input` when it is sent to a remote that
    /// is not in use, or None to give it (plugins act on the remote in
    /// use only: plan 20261028_04, 3.10 item 3).
    fn refuse_inactive(input: &Self::Input) -> Option<Vec<Self::Event>>;
    ```

    `NetInput::Background(on)` is given to each link as
    `Session::background(on || !active)`, as now. `Client<S: Session>` is
    what the app holds:

    ```rust
    impl<S: Session> Client<S> {
        pub fn spawn(config: ClientConfig, keys: Box<dyn KeyStore>) -> Self;
        pub fn spawn_tapped(config: ClientConfig, keys: Box<dyn KeyStore>,
            tap: impl Fn(&S::Event, u64) + Send + 'static) -> Self;
        /// Routed by S::route.
        pub fn send(&self, input: S::Input);
        pub fn poll(&self) -> impl Iterator<Item = S::Event> + '_;
        pub fn wait_timeout(&self, timeout: Duration) -> Option<S::Event>;
        pub fn link_bytes(&self) -> u64;
        pub fn terminals(&self) -> &Terminals;
    }
    ```

    `ClientConfig` is `CompanionConfig` without `voice` and
    `dictation_silence`, with the same defaults; `default_device_name`,
    `device_name_from` and `default_socket_path` move with it. The
    constants `Backoff`, `CHECK_TIMEOUT`, `PAIRING_RETRY`,
    `PAIRING_WINDOW`, `RESULT_GRACE` and `REVOKE_TIMEOUT` move to
    `libflankr::net`.
13. **The companion on top.** `State` implements `Session` with
    `Input` and `Event` as they are. `Event` gets `From<NetEvent>`,
    mapping each to its variant of the same name. `State::route` gives
    what `on_input` gives today: `Pair`, `CancelPairing`, `RemoveRemote`,
    `SetNickname`, `SetCollapsedWorkspaces`, `SwitchRemote` and
    `Background` to `Net`; `ToRemote` to `Remote`; `Settings` to
    `AllKept("settings", …)`; `Speaking`, `Listening`, `Memory` and
    `ClearCache` to `All`; `DrawerShown` to `ActiveKept("drawer", …)`;
    everything else to `Active`. `refuse_inactive` is today's
    `plugin_refusal`. `Companion` wraps a `Client<State>` with the same
    public methods it has now. `CompanionConfig` stays and converts to a
    `ClientConfig`; its `voice` and `dictation_silence` go to `State` as
    `net.rs` passes them now.
14. **A small client of libflankr's own proves the split.**
    `crates/libflankr/examples/agents.rs` implements `Session` in under
    300 lines: it says hello, lists agents with `agents.list`, prints
    the plugins `hello` lists, and calls one with `plugin.call` when
    given `--plugin <ns> <method> <params>`. It reads the same data
    folder as the companion's `examples/text.rs`, so it uses a remote
    the companion already paired. It does not depend on
    flankr-companion.

## 4. Steps

Every step is one commit to libflankr followed by one commit to
flankr-companion (Critical Rule 3.1), each passing
`cargo fmt -p <crate> -- --check`, `cargo clippy -p <crate> --all-targets`
with no new warnings, and `cargo test -p <crate>`. flankr-companion's
tests (`tests/blob.rs`, `tests/connection.rs`, `tests/link.rs`,
`tests/terminal.rs`, the 236 in `client.rs` and the rest) are not
changed by any step except to update a `use` of a private item that
moved. `apps/companion` and `flankr-audio` build after every step
without a change to their source.

1. **The crate.** `crates/libflankr/Cargo.toml` with decision 3's
   dependencies, `src/lib.rs` with decision 2's re-exports and the
   crate's documentation, and the workspace member in the root
   `Cargo.toml`, in the same commit (Rule 3.1's exception).
   **Done when:** `cargo test -p libflankr` passes and
   `cargo build --workspace` builds.
2. **`scan` and `terminal`.** Both move whole (decision 7);
   flankr-companion's modules become `pub use libflankr::scan::*;` and
   `pub use libflankr::terminal::*;`.
   **Done when:** their tests pass in libflankr, flankr-companion's pass
   unchanged, and `flankr_companion::scan::read` and
   `flankr_companion::Terminals` name libflankr's items.
3. **`keys` and `LastSession`.** `keys` moves whole; `LastSession` moves
   to `libflankr::remote_state` (decision 7). flankr-companion's `keys`
   becomes a re-export, and its `remote_state` re-exports `LastSession`.
   **Done when:** `FileKeyStore` opens the key files a 0.8.16 build
   wrote (a test with a copy of one), and every test passes.
4. **`RemoteStore`.** As decision 8, with `RemoteState` in
   flankr-companion becoming a wrapper.
   **Done when:** a `state.redb` and `sessions.redb` written by 0.8.16
   (test fixtures, made by the 0.8.16 code before this step) open and
   read the same through the wrapper, and every test passes.
5. **`blob`.** As decision 9.
   **Done when:** `tests/blob.rs` passes unchanged, and a libflankr
   test drives an image upload and a file download through `Blobs`
   alone.
6. **`Output` and `Core`.** As decisions 10 and 11. This is the largest
   step; it may be split into several commit pairs, one kind of request
   at a time (hello and capabilities, then pings, then plugins, then
   terminals), each passing every test.
   **Done when:** `State` has no field that decision 11 gives to
   `Core`; the 236 `client.rs` tests pass unchanged; and libflankr has
   tests of its own for `Core`'s hello, ping timeout, plugin call and
   reply routing.
7. **`Session`, `Client` and `net`.** As decisions 12 and 13. `net.rs`
   moves to libflankr and stops naming `State`, `Input` or `Event`.
   **Done when:** `tests/connection.rs`, `tests/link.rs` and
   `tests/terminal.rs` pass unchanged against `Companion`, and
   `examples/text.rs` pairs with and talks to a local daemon as before.
8. **The example and libflankr 0.1.0.** `examples/agents.rs` as decision
   14; the `libflankr 0.1.0` entry in `VERSIONS.md`, listing the public
   API, and the tag `libflankr-v0.1.0`.
   **Done when:** with a daemon running and a remote paired by the
   companion's example, `cargo run -p libflankr --example agents` prints
   the agents and the plugins, and a `--plugin` call to the planning
   plugin prints its result.
9. **flankr-companion 0.8.17 and the app.** The patch bump with its
   `VERSIONS.md` entry and tag `flankr-companion-v0.8.17` (decision 6);
   `apps/Cargo.lock` updated. The app's version does not change, since
   nothing a user sees does (FLANKR RULE 1.2). On the S23, a build of
   the app on 0.8.17:
   - reconnects to the Mac mini's daemon without pairing again;
   - pairs fresh by the QR code and by link;
   - opens a terminal, uploads an image and downloads a file;
   - lists and runs a plugin from the ⋮ menu.

   **Done when:** all of those work, `cargo semver-checks` (or, without
   it, a diff of `cargo doc`'s item list) shows no removed or changed
   public item in flankr-companion, and this plan takes the amendment
   that marks it `Implemented`.

## 5. What comes after

- **The projects and editor plugins plan:** the daemon's projects list
  (herdr's panes plus `~/.config/flankr/projects.toml`), a `project`
  field on `plugin.call`, plugin subscriptions, and the
  `dev.flankr.plugins.files` and `dev.flankr.plugins.symbols` plugins,
  with their typed clients in libflankr behind features.
- **libhardline's link-protocol plan**, in `~/src/libhardline`:
  channels and `Hello` versioning. LSP remoting waits for it, on the
  owner's instruction of 2026-12-05 ("hold off on lsp until the
  hardline link protocol"), and is then planned on its channels.

## Amendment — 2026-12-05 17:59 EST: approved by the owner; implementation started, and this document is now immutable

The owner approved this plan on 2026-12-05 ("approve and implement, in
another subagent on a main-desktop branch"). Implementation starts with
step 1, on the branch `main-desktop`. From now on this document changes
only by amendments, on the owner's explicit instruction (Rule 1.5).

## Amendment — 2026-12-05 19:11 EST: sans-IO connections with async traits, runtimes behind features

The owner, 2026-12-05: "connections in libflankr should be sans-io with
async traits, connection threads or similar enabled via features"; to the
proposal below, "yes, include async-io".

This replaces decision 4 ("The runtime stays tokio"), decisions 12 and 13,
and steps 7, 8 and 9. Decisions 1 to 3, 5 to 11 and 14 and steps 1 to 6
stand, except that decision 3's `tokio` becomes optional (item 3 here)
and decision 14's example uses the `tokio` runtime.

1. **A sans-IO connection machine.** `libflankr::net::Net<S: Session>`
   is a state machine with no I/O, no threads and no clock of its own,
   for every remote at once. It takes `NetIn` and gives `NetOut`:

   ```rust
   pub enum NetIn<S: Session> {
       Input(S::Input),                                   // from the app
       Dialed { remote: RemoteKey },                      // a stream is open
       DialFailed { remote: RemoteKey, error: String },
       Bytes { remote: RemoteKey, bytes: Vec<u8> },       // read from it
       Written { remote: RemoteKey, transfer: Option<u32> },
       Closed { remote: RemoteKey },
       Tick(Duration),                                    // the time now
   }
   pub enum NetOut<S: Session> {
       Dial { remote: RemoteKey, to: Dial },    // a Unix socket path or a TCP address
       Write { remote: RemoteKey, bytes: Vec<u8>, transfer: Option<u32> },
       Close { remote: RemoteKey },
       WakeAt(Duration),                        // give Tick no later than this
       Event(S::Event),
   }
   ```

   `RemoteKey` names the local socket, a paired remote, or a pairing or
   probe attempt. The Noise link, the pairing request and the reconnect
   handshake go through libhardline-core's sans-IO `Connection` and
   pairing machines, so `Net` passes raw bytes in and out. Everything in
   today's `net.rs` that is not I/O is the machine's: backoff, probes,
   the pairing window, revokes, the remotes list, routing (`Route`,
   `refuse_inactive`, the kept inputs of decision 12 as amended) and the
   per-link `Session`s. The stores stay synchronous traits handed to
   `Net`, as libhardline's vaults are: `KeyStore`, and `RemoteStore`'s
   small redb files.
2. **`Session`, `Route` and `NetInput`/`NetEvent`** are as decision 12
   gives them, with the trait's methods taking the time from `Net`.
   `Client` is no longer part of the core: see item 3.
3. **Async traits and a driver.** `libflankr::drive(net, runtime).await`
   runs the machine over a runtime-neutral trait, written with native
   `async fn` in traits (no `async-trait` crate):

   ```rust
   pub trait Runtime {
       type Stream: Stream;
       async fn dial(&self, to: &Dial) -> std::io::Result<Self::Stream>;
       async fn sleep_until(&self, at: Duration);
       fn now(&self) -> Duration;
   }
   pub trait Stream {
       async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize>;
       async fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()>;
   }
   ```

   An app with its own event loop can feed `Net` itself instead.
   Features, none by default (the machine, `Session`, `Core` and the
   traits build without a runtime):
   - `tokio`: a `Runtime` on tokio's TCP, Unix sockets and timers;
   - `async-io`: a `Runtime` on `async-net` and `async-io`, for smol
     or async-std apps;
   - `thread`: `Client<S>`, a dedicated thread running a current-thread
     tokio runtime, with `spawn`, `spawn_tapped`, `send`, `poll`,
     `wait_timeout`, `link_bytes` and `terminals` as decision 12 gave
     them; it enables `tokio`. `ClientConfig` and the device-name and
     socket-path defaults are under it.
4. **The companion** depends on libflankr with `thread`. `Companion`
   wraps `Client<State>` with the same public methods, as decision 13
   said; `State::route` and `refuse_inactive` are as there.
5. **Steps.**
   - **7. The machine.** Items 1 and 2. **Done when:** libflankr tests
     drive `Net` with no runtime, through scripted `NetIn`s and a memory
     key store, through pairing (words and device code), reconnecting
     with backoff, a ping timeout, switching remotes and each `Route`.
   - **8. The drivers.** Item 3 and 4. **Done when:**
     `tests/connection.rs`, `tests/link.rs` and `tests/terminal.rs` pass
     unchanged against `Companion` on `thread`; a libflankr test runs
     the same pairing and reconnect through `drive` on both `tokio` and
     `async-io`; and `examples/text.rs` pairs with and talks to a local
     daemon as before.
   - **9. The example and libflankr 0.1.0,** as the old step 8, with
     `examples/agents.rs` on the `tokio` runtime through `drive`.
   - **10. flankr-companion 0.8.17 and the app,** as the old step 9.
