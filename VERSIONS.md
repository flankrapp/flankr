# VERSIONS

Each change of the crate version and the public API changes it carries
(AGENTS.md, Rule 5). Internal changes are not listed, and there is no entry
without a version change. Entries are appended, oldest first, and never
edited.

## 0.1.0 — 2026-08-31 (`a53c2a2`, tag `v0.1.0`)

Initial version. Recorded retroactively on 2026-10-22 from the commit; the
tag was added on 2026-10-22.

- `handlr` is an application: the voice CLI binary. Its library target exists
  for the binary and tests, and has no public API under Rule 5.5.
- The workspace crates `libherdr` (`88625e2`) and `libinfer` (`2b85d0a`)
  were introduced at 0.1.0 as path dependencies of handlr, not separately
  released or tagged.

## libherdr 0.2.0 — 2026-10-23 (the commit tagged `libherdr-v0.2.0`)

The first separately numbered version of the workspace crate `libherdr`
(plan 20261022_03, the 16:23 EDT amendment). It is still a path dependency
of handlr, not published. Its tags carry the crate's name, so they are not
confused with handlr's own `v<version>` tags.

- **Breaking:** `PaneInfo` gains `agent_session: Option<AgentSession>`,
  taken out of `extra`. `PaneInfo` is an exhaustive struct.
- **Breaking:** `HerdrRequest::InspectPane` gains `source: ReadSource`. It
  is an exhaustive enum variant.
- **Breaking:** `MockState` gains `read_log`. It is a public struct.
- **Breaking, in behaviour:** `pane.read` now sends `lines`, herdr's own
  parameter name, as well as the old `count`. herdr therefore honours the
  requested line count, which it did not before.
- **Added:**
  - `AgentSession` (`source`, `agent`, `kind`, `value`, and `id()`);
  - `ReadSource` (`visible`, `recent`, `recent_unwrapped`, `detection`);
  - `HerdrRequest::inspect_pane_from` and
    `HerdrClient::inspect_pane_from(pane_id, lines, source)`.

## libhandlr_proto 0.1.1 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.1.1`)

The first separately numbered version of the workspace crate
`libhandlr_proto`, which was 0.1.0 from its first commit. It is a path
dependency of handlr and handlr-companion, not published. Its tags carry the
crate's name, as libherdr's do. Strictly additive (plan 20261023_05,
section 4, as amended at 15:45 EDT):

- **Added:**
  - `common::methods::SPEECH_SUMMARIZE` (`"speech.summarize"`);
  - `common::SpeechSummarizeParams` (`pane_id`, `ts`, `text`) and
    `common::SpeechSummarizeResult` (`spoken: Option<String>`, `complex`);
  - `envelope::codes::UNAVAILABLE` (-32015). `codes::ALL` is unchanged, so
    its type stays `[i64; 15]`.

## libhandlr_proto 0.1.2 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.1.2`)

Strictly additive (plan 20261023_05, the 16:28 EDT amendment, A4 and A6):

- **Added:**
  - `common::methods::CLIENT_OPTIONS` (`"client.options"`);
  - `common::ClientOptionsParams` (`spoken_output`), whose unknown fields
    are ignored.

## libhandlr_proto 0.2.0 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.2.0`)

Not strictly additive (plan 20261023_05, the 16:56 EDT amendment, "both
versions in the answer"):

- **Breaking:** `common::SpeechSummarizeResult` loses `spoken` and gains
  `read` (`String`, always present: the reply under the reading rules)
  and `summary` (`Option<String>`: Gemini's, when one was made).

## libhandlr_proto 0.3.0 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.3.0`)

Not strictly additive (plan 20261023_04, the 17:04 EDT amendment, A4):

- **Breaking:** `common::AgentInfo` gains `turn: Option<Turn>`, left out
  of the wire when absent and read as absent when missing. `AgentInfo` is
  an exhaustive struct.
- **Added:**
  - `common::Turn`, `Working { line }`, `Stopped { line }` or
    `Asking { question }`, an object tagged by `state` on the wire
    (`{"state": "stopped", "line": "Done."}`);
  - `common::TURN_TEXT_MAX` (200), the longest text a `Turn` carries.

## libhandlr_proto 0.3.1 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.3.1`)

Additive, by the owner's ruling (2026-10-23: "I would consider it
additive, just patch level"; Rule 5.4 would count a field added to a
public struct as not strictly additive):

- **Added:** `common::ClientOptionsParams::background` (`bool`, defaulted
  on the wire): the companion's link sleeps, and the daemon sends it only
  what needs the user.

## libhandlr_proto 0.3.2 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.3.2`)

Additive:

- **Added:** `common::PingParams` (`active: Option<bool>`), `ping`'s params:
  the companion says whether the app is in front.

## libhandlr_proto 0.3.3 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.3.3`)

Additive, by the owner's ruling ("appending to a struct is additive"):

- **Added:**
  - `common::Link` (`text`, `url`): a repowiki link for a `docs/…` path;
  - `common::Entry::links` (`Vec<Link>`, defaulted and left out of the
    wire when empty);
  - `common::PendingQuestion::about_plan` (`bool`), `plan`
    (`Option<String>`, the plan's spoken name) and `links`
    (`Vec<Link>`), each defaulted and left out of the wire when empty:
    the companion offers approve, improve and implement for a question
    about a plan (plan 20261022_03, the 21:57 EDT amendment).

## libhandlr_proto 0.3.4 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.3.4`)

Additive, by the owner's ruling ("appending to a struct is additive"):

- **Added:** `common::Entry::origin` (`Option<String>`, defaulted and left
  out of the wire when absent): an entry that is context rather than the
  user's or the agent's own words, and where it is from: `"task"`,
  `"peer:<name>"`, `"agent:<id>"`, `"recap"` or `"compact"`.

## libherdr 0.3.0 — 2026-10-23 (the commit tagged `libherdr-v0.3.0`)

Not strictly additive (plan 20261023_03, step 1: herdr's focus and pane
lifecycle, pushed):

- **Breaking:** `events::Subscription` gains `PaneFocused`, `TabFocused`,
  `PaneUpdated` and `PaneClosed` (`pane.focused`, `tab.focused`,
  `pane.updated`, `pane.closed`, with no fields). `Subscription` is an
  exhaustive enum.
- **Breaking:** `Subscription::pane_id` returns `Option<&str>`: `None`
  for the four new subscriptions, which herdr does not scope to a pane.
- **Breaking:** `events::HerdrEvent` gains `PaneFocused { pane_id,
  workspace_id }`, `TabFocused { tab_id, workspace_id }`,
  `PaneUpdated(Box<PaneInfo>)` and `PaneClosed { pane_id, workspace_id }`,
  decoded from `pane_focused`, `tab_focused`, `pane_updated` and
  `pane_closed` (or the dotted spellings). `HerdrEvent` is an exhaustive
  enum; these events were `Other` before.
- **Added:** `Subscription::focus_and_panes()`, the four as an array.

## libhandlr_proto 0.3.5 — 2026-10-23 (the commit tagged `libhandlr_proto-v0.3.5`)

Additive, by the owner's rulings ("appending to a struct is additive";
"same with open enums, not closed"): new methods, new types, and two
new enums that are open (plan 20261023_03, step 2, as amended at 14:54
and 22:55 EDT):

- **Added:**
  - `common::methods::SESSION_SUBSCRIBE`, `SESSION_UNSUBSCRIBE`,
    `SESSION_HISTORY` and the notification `SESSION_DELIVERY`;
  - `common::Serial` (`file`, `line`, `slot`), with `new`, `file_hash`
    (FNV-1a), `to_u64`, `from_u64`, `same_file`, `PartialOrd` (`None`
    across files), `Display` and `FromStr` (`"3fa9c21e:412.2"`), and
    serde as that string; `common::ParseSerialError`;
    `common::SERIAL_LINE_MAX`;
  - `common::Section` (`serial`, `kind`, `entries`, `card`),
    `common::CardBody` (`card`, `live`, `title`, `text`, `confirm_id`,
    `about_plan`, `links`);
  - `common::SectionKind` (`turn`, `text`, `tool`, `card`, `context`)
    and `common::CardKind` (`approval`, `question`, `broke`, `finished`),
    both `#[non_exhaustive]` with an `Unknown` variant that any other
    kind reads as;
  - `common::SessionSubscribeParams`, `SessionSubscribeResult`,
    `SessionDelivery` (with `removed`, the serials of sections to drop),
    `SessionRef`, `SessionUnsubscribeParams`, `SessionHistoryParams`,
    `SessionHistoryResult`, and `common::delivery_reasons`;
  - `common::SUBSCRIBE_SECTIONS_DEFAULT` (50), `SECTIONS_MAX` (200),
    `HISTORY_SECTIONS_DEFAULT` (100), `SUBSCRIPTIONS_MAX` (8);
  - `envelope::codes::TOO_MANY_SUBSCRIPTIONS` (-32012),
    `SUBSCRIPTION_NOT_FOUND` (-32013) and `SESSION_CHANGED` (-32014).
    `codes::ALL` is unchanged, so its type stays `[i64; 15]`.

## libhandlr_proto 0.3.6 — 2026-10-24 (the commit tagged `libhandlr_proto-v0.3.6`)

Additive, by the owner's rulings ("appending to a struct is additive";
new items are additive): appended struct fields, all serde-defaulted so
that messages without them read as before, and new types, constants and
a method (plan 20261024_01, step 1, as amended at 00:03 EDT):

- **Added:**
  - `common::Section::index` (default 0, left out of the wire when 0);
  - `common::Slot` (`index`, `serial`, `kind`, `lines`, `chars`, `rev`);
  - `common::SLOTS_MAX` (2000), `LIVE_INLINE` (8) and
    `CONTENT_LIMIT_DEFAULT` (50);
  - `common::SessionSubscribeParams::outline` and `from`;
  - `common::SessionDelivery::slots`, `removed_index`, `first` and
    `last`;
  - `common::methods::SESSION_CONTENT` (`session.content`), with
    `common::SessionContentParams` (`subscription_id`, `from`, `to`,
    `limit`, `slots_only`) and `common::SessionContentResult`
    (`sections`, `slots`, `removed_index`, `first`, `last`, `more`).
- `envelope::codes::SESSION_CHANGED` (-32014), already there since
  0.3.5, is also what `session.content` answers for a file the
  subscription has moved off; its value is unchanged.

## libhandlr_proto 0.3.7 — 2026-10-24 (the commit tagged `libhandlr_proto-v0.3.7`)

Additive, by the owner's ruling ("appending to a struct is additive"):
two appended, serde-defaulted fields (plan 20261024_01, the CHANGES.md
departure of 2026-10-24 on the daemon epoch):

- **Added:**
  - `common::SessionSubscribeParams::epoch`, the epoch of the outline a
    resuming client holds;
  - `common::SessionDelivery::epoch`, the epoch an outline delivery's
    indexes are of.
- **Changed meaning, in outline mode only:** `SessionDelivery::reset`
  drops only the outline; contents stay valid by serial. Outline mode
  came in 0.3.6 and has no client yet.

## libhandlr_proto 0.3.8 — 2026-10-24 (the commit tagged `libhandlr_proto-v0.3.8`)

Additive, by the owner's rulings ("appending to a struct is additive", and
plan 20261024_02, decisions 6 and 7: "a patch release"): a new method and
an appended, serde-defaulted field (plan 20261024_02, step 2):

- **Added:**
  - `common::methods::LINK_UNPAIR` (`link.unpair`), with
    `common::LinkUnpairParams` and `common::LinkUnpairResult`, both `{}`:
    over a paired link, the daemon forgets the calling device and closes
    the link;
  - `common::ClientOptionsParams::general_agent`, true when left out:
    while false, the daemon starts no Gemini turn for the client.
- **Changed:** `ClientOptionsParams::default()` has `general_agent: true`;
  the other options still default to off.

## libhandlr_proto 0.3.9 — 2026-10-24 (the commit tagged `libhandlr_proto-v0.3.9`)

Additive, by the owner's rulings ("appending to a struct is additive", and
the CHANGES.md entries of 2026-10-24 12:06 EDT: "a patch release"): four
appended, serde-defaulted fields and a constant (plan 20261022_03, the L3
amendments of 2026-10-24 11:54, 12:06 and 12:27 EDT):

- **Added:**
  - `common::Entry::text`, the entry's full redacted text, up to the
    reader's limits; `summary` stays the 500-character form;
  - `common::CardBody::points`, a point-by-point summary of a Finished
    card's reply, at most `common::CARD_POINTS_MAX` (6) lines;
  - `common::CardBody::spoken`, the text to read aloud for the card;
  - `common::Slot::bookend`, true on a Finished card's outline slot, for
    the scrollbar's section labels.

## libflankr_proto 0.3.10 — 2026-10-27 (the commit tagged `libflankr_proto-v0.3.10`)

The first release under the crate's new name (plan 20261025_01); 0.3.9 was
libhandlr_proto's. Additive, by the owner's rulings ("appending to a struct
is additive", and plan 20261027_02, decision 7: "libflankr_proto gets a
patch release"): two new types, an appended, serde-defaulted field, a
notification and an error code (plan 20261027_02, step 3, with the
amendment of 00:59 EDT naming them `llm`):

- **Added:**
  - `companion::LlmInfo { general_agent, summaries, reason }`, what the
    daemon's `[llm]` makes available, with `LlmInfo::available()`;
  - `companion::HelloResult::llm`, `None` from an older daemon, which
    means both available;
  - `companion::methods::SERVER_CAPABILITIES` (`server.capabilities`),
    daemon to phone, with `companion::ServerCapabilities { llm }`, sent
    whenever what the daemon offers changes;
  - `envelope::codes::LLM_UNAVAILABLE` (-32016): a turn refused because
    the general agent is not available, its message the reason.
    `codes::ALL` is unchanged.

## libflankr_proto 0.3.11 — 2026-10-27 (the commit tagged `libflankr_proto-v0.3.11`)

Additive, by the owner's ruling ("appending to a struct is additive"): two
appended, serde-defaulted fields (plan 20261027_04, step 3, with the
amendments of 11:20 EDT and the settings plan's of 11:27 EDT):

- **Added:**
  - `companion::TurnStartParams::session: Option<String>`, the pane id of
    the session the phone has open, so it is the turn's current agent;
    `None` from the overview and from older apps;
  - `common::ClientOptionsParams::tab_follows_focus: bool`, off when left
    out: when on, the general agent's `focus_project` also moves herdr's
    focused tab.

## libflankr_proto 0.3.12 — 2026-10-27 (the commit tagged `libflankr_proto-v0.3.12`)

Additive, by the owner's ruling ("appending to a struct is additive"): one
appended, serde-defaulted field (plan 20261023_02, the 2026-10-27 13:25 EDT
amendment):

- **Added:** `common::AgentsSendParams::confirmed: bool`, off when left out
  and not written when off: the user approved the send in the app already,
  so a companion that may approve sends it without a confirmation.

## libflankr_proto 0.3.13 — 2026-10-27 (the commit tagged `libflankr_proto-v0.3.13`)

Additive, by the owner's ruling ("appending to a struct is additive", and
plan 20261027_06, decision 5: "a patch release"): one new type and one
appended, serde-defaulted field (plan 20261027_06, step 2):

- **Added:**
  - `common::Answer { label, style, sends, starts, command, answers }`, one
    suggested answer to a pending question, its texts filled by the
    daemon's `SUGGESTIONS.md` rules;
  - `common::PendingQuestion::answers: Vec<Answer>`, empty when left out
    and not written when empty: the answers to offer, in order; empty from
    an older daemon.
- **Changed (documentation only):** `PendingQuestion::about_plan` and
  `PendingQuestion::plan` now say what the daemon fills them with (the
  `plan` rule matched, and the plan as its answers name it).

## libflankr_proto 0.4.0 — 2026-10-27 (the commit tagged `libflankr_proto-v0.4.0`)

A minor bump by the owner's ruling for this change only (plan 20261027_07,
the 20:44 EDT amendment), although every change below is additive: the
terminal mode's protocol (plan 20261027_07, step 2, with the 14:23 EDT
amendment's split flag byte). `companion::VERSION` stays 1 and the link's
prologue `flankr.link/1`.

- **Added:**
  - `link`: the flag byte is two nibbles, flags low (bit 0 more, bits 1-3
    reserved) and kind high (0 JSON-RPC, 1 terminal frame, 2-14 reserved,
    15 extended); `0x00`/`0x01` are unchanged. `KIND_JSON`, `KIND_TERMINAL`,
    `KIND_EXTENDED`; `Kind { Json, Terminal }` and `Message { Json(Vec<u8>),
    Terminal(Vec<u8>) }`, both non-exhaustive; `LinkStream::recv`,
    `send_terminal` and `send_kind`; `LinkReader::recv`;
    `LinkWriter::send_terminal` and `send_kind`. `recv` is `BadFrame` on a
    reserved flag bit, a reserved or extended kind, or a kind that changes
    mid-message.
  - `common::methods::TERMINAL_OPEN`, `TERMINAL_CLOSE`, `TERMINAL_ACK`,
    `TERMINAL_INPUT_ARM`, `TERMINAL_INPUT`, `TERMINAL_CLOSED`, and their
    types `TerminalOpenParams { pane_id, cols_hint, rows_hint }`,
    `TerminalOpenResult { terminal_id, cols, rows }`,
    `TerminalCloseParams`, `TerminalAckParams { terminal_id, seq }`,
    `TerminalInputArmParams`, `TerminalInputArmResult { expires_in_s }`,
    `TerminalInputParams { terminal_id, keys }`, `TerminalClosedParams
    { terminal_id, reason }` and the open `TerminalClosedReason { PaneClosed,
    AgentChanged, InputRevoked, Closed, Unknown }`; `TERMINAL_INPUT_MAX`
    (64) and `TERMINAL_INPUT_ARM_SECS` (60).
  - `companion::TerminalInfo { input }`, and `terminal: Option<TerminalInfo>`
    appended to `companion::HelloResult` and `companion::ServerCapabilities`,
    `None` when left out and not written when `None`.
- **Unchanged:** `recv_message` reads kind 0 only and is `BadFrame` on any
  other flag byte, exactly as before.

## libherdr 0.3.1 — 2026-10-27 (the commit tagged `libherdr-v0.3.1`)

Additive, by the owner's ruling ("appending to a struct is additive") and
plan 20261027_07's 20:44 EDT amendment ("a patch"): one appended,
serde-defaulted field on a request variant, and two new functions (plan
20261027_07, the 14:23 EDT amendment's ANSI read):

- **Added:**
  - `ReadFormat { Text, Ansi }` (default `Text`, serialised `"text"` and
    `"ansi"`), re-exported from the crate root;
  - `HerdrRequest::InspectPane::format: ReadFormat`, `Text` when left out
    and not sent when `Text`, so existing `pane.read` requests are
    byte-identical;
  - `HerdrRequest::inspect_pane_as(pane_id, lines, source, format)` and
    `HerdrClient::inspect_pane_as(pane_id, lines, source, format)`.

## libflankr_proto 0.4.1 — 2026-10-27 (the commit tagged `libflankr_proto-v0.4.1`)

Additive (a new method and its types; plan 20261022_03's L3 amendment on
the terminal view's drag):

- **Added:** `common::methods::TERMINAL_SCROLL` (`terminal.scroll`),
  `TerminalScrollParams { terminal_id, lines }` (positive back into the
  scrollback) and `TerminalScrollResult { offset_from_bottom,
  max_offset_from_bottom }`, the pane scrolled as a mouse wheel does, gated
  as `terminal.input` is.

## libflankr_term 0.1.1 — 2026-10-28 (the commit tagged `libflankr_term-v0.1.1`)

This is the crate's first entry: 0.1.0, its first release (plan
20261027_07, step 1), had none.

Additive (a new type and appended fields, by the owner's ruling that
appending to a struct is additive; plan 20261027_08, decision 9):

- **Added:** `Cursor { col, row, visible, shape, mouse_reporting,
  alternate_screen, stale }`.
- **Added:** `Grid::cursor: Option<Cursor>` (appended, `serde(default)`).
  `Grid::from_lines`, and so `parse_ansi`, give `None`.
- **Added:** `Frame::cursor: Option<Cursor>` (appended, `serde(default)`),
  written by `Frame::encode` as a 7-byte trailer after the rows when
  `Some` (`u8 1, u16 col, u16 row, u8 bits, u8 shape`; bits 0-3 visible,
  mouse reporting, alternate screen, stale; bits 4-7 zero) and read by
  `Frame::decode` when present. A frame without a cursor encodes byte for
  byte as in 0.1.0, and 0.1.0 bytes decode unchanged; any other trailing
  bytes are still `DecodeError::TrailingBytes`.
- **Added:** `Frame::encode_with(cursor: bool)` and
  `Frame::encoded_len_with(cursor: bool)`: `encode_with(false)` leaves the
  trailer out, for a phone that did not ask for it. `CURSOR_TRAILER_LEN`
  (7).
- **Added:** `Screen::cursor()`, the newest frame's cursor.
- `Mirror` carries a grid's cursor in every frame made from it, and a
  grid that differs from the last only in its cursor makes a frame with no
  rows.

## libflankr_proto 0.4.2 — 2026-10-28 (the commit tagged `libflankr_proto-v0.4.2`)

Additive (new methods and types, appended fields and open enums, by the
owner's ruling that appending to a struct is additive, and the same with
open enums; plan 20261027_08, decision 10):

- **Added:** `TerminalOpenParams::cursor: bool` (appended, default false,
  not written when false): the phone reads libflankr_term 0.1.1's cursor
  trailer.
- **Added:** `TerminalOpenResult::cursor: bool` (appended, default false,
  not written when false): this terminal's frames carry the trailer; and
  `TerminalOpenResult::source: TerminalSource` (appended, default `Poll`).
- **Added:** `TerminalSource { Poll, Attached, Unknown }`, open
  (`non_exhaustive`; a source this crate does not know reads as
  `Unknown`), snake case.
- **Added:** `companion::TerminalInfo::mouse: bool` (appended, default
  false, not written when false): the daemon serves `terminal.mouse`.
- **Added:** `common::methods::TERMINAL_MOUSE` (`terminal.mouse`) with
  `TerminalMouseParams { terminal_id, kind, col, row, modifiers }`, the
  kind flattened into the object (`{"terminal_id": 1, "kind": "down",
  "button": "left", "col": 4, "row": 2}`; `modifiers` defaults to 0 and is
  not written when 0); `TerminalMouseKind { Down { button }, Up { button },
  Drag { button }, Moved, Unknown }`, open; `MouseButton { Left, Right,
  Middle }`. Answered `{}`.
- **Added:** `common::methods::TERMINAL_RESIZE` (`terminal.resize`) with
  `TerminalResizeParams { terminal_id, cols, rows }`, answered `{}`.

`companion::VERSION` stays 1 and the link prologue `flankr.link/1`.

## libherdr_term 0.2.0 — 2026-10-28 (the commit tagged `libherdr_term-v0.2.0`)

The crate's first entry; 0.1.0 (plan 20261027_08, steps 2-4, with the
fake server and typed characters as key events of steps 7-8) had none. Not
strictly additive (plan 20261022_03's L3 amendment on the keys row):

- **Breaking:** `convert::KeyToken` gains `Modified { code, modifiers }`
  (crossterm bits: Ctrl 2, Alt 4), for `alt+<char>`, `ctrl+alt+<a-z>` and
  `ctrl+`/`alt+` before the named keys; `KeyToken` is an exhaustive enum.

## libflankr_proto 0.4.3 — 2026-10-28 (the commit tagged `libflankr_proto-v0.4.3`)

Strictly additive (plan 20261028_01, step 1 and the 13:03 EDT amendment's
item 7), behind the `link` feature:

- **Added:** `link::fingerprint(key: &[u8; 32]) -> [u8; 32]`, BLAKE2s-256
  over a link static public key.
- **Added:** `link::remote_id(key) -> String`, the first 8 bytes of the
  fingerprint as 16 lower-case hex digits; `link::REMOTE_ID_LEN` (8).
- **Added:** `link::fingerprint_text(key) -> String`, the shown
  fingerprint, the first 8 hex digits in two groups (`3f9a 12c4`).
- **Added:** `link::confirmation_code(key) -> String`, six zero-padded
  decimal digits: the first 20 bits of BLAKE2s-256 over
  `link::CONFIRMATION_CONTEXT` (`b"flankr.pair.confirm/1"`) and the key,
  modulo 1,000,000.

`companion::VERSION` stays 1 and the link prologue `flankr.link/1`.

## flankr-companion 0.2.0 — 2026-10-28 (the commit tagged `flankr-companion-v0.2.0`)

The crate's first entry; 0.1.0 had none. Several paired remotes (plan
20261028_01, steps 2-4). Not strictly additive:

- **Breaking:** `KeyStore`: `server`, `set_server` and `forget` removed;
  `remotes`, `set_remotes` and `delete_static_key` added; `static_key` and
  `generate_static_key` take a key name.
- **Breaking:** `ServerRecord` gains `id: RemoteId`, `paired_at:
  Option<u64>`, `key_name: String` and `signing_key: Option<String>`
  (reserved); `ServerRecord::new` and `host` added.
- **Breaking:** `Input::CancelPairing` and `Input::RemoveRemote(RemoteId)`
  added to the closed `Input`; `Input::Unpair` now removes the active remote.
- **Breaking:** `Event::Remotes(Vec<RemoteInfo>)`, `Event::RemoteRemoved
  { id, name, daemon }` and `Event::RemoteUpdated { id, name }` added to the
  closed `Event`; `Event::PairingCode` gains `confirmation`; `Event::Unpaired`
  is given when the last remote is removed.
- **Breaking:** `Output::Forget { daemon }` becomes `Output::Remove { id,
  daemon }`.
- **Breaking:** `CompanionConfig` gains `data_dir` and `pairing_window`.
- **Breaking (behaviour):** a second pairing no longer replaces the first:
  it pairs beside the open connection and is added to the list; each remote
  gets its own phone key (`noise.static.<id>`); nothing is stored until the
  daemon accepts; the single `server` record is migrated into the `remotes`
  list on first read.
- **Added:** `RemoteId`, `Remotes`, `RemoteInfo`, `RemoteState` (redb
  4.4.0, a `meta` table per remote), `LEGACY_KEY_NAME`, `MAX_REMOTES`,
  `REVOKE_TIMEOUT`, `State::hello_request`, `keys::{encode_remotes,
  decode_remotes, decode_legacy_server, migrated}`.

## libflankr_proto 0.5.0 — 2026-10-28 (the commit tagged `libflankr_proto-v0.5.0`)

Plan 20261028_01, the six-word pairing step (amendments of 13:59, 14:37,
14:40 and 14:44 EDT).

- **Breaking:** `link::confirmation_code` and `link::CONFIRMATION_CONTEXT`
  removed (the six-digit code is dropped).
- **Breaking:** `PairingPayload` gains `offer: Option<[u8; 16]>`;
  `PAIRING_VERSION` is now 3, written when `offer` is `Some` (version 2 is
  still written without one, and both are read). Decoders of 0.4.3 and
  earlier refuse a version 3 payload as unknown.
- **Added:** `LinkError::Pairing(PairMessageError)` (`LinkError` is
  non-exhaustive).
- **Added:** `OFFER_LEN`, `PAIRING_VERSION_NO_OFFER`, `generate_offer`.
- **Added:** `pairing_words`, `pairing_words_text`, `fingerprint_words`,
  `fingerprint_words_text`, `PAIRING_WORDS_CONTEXT`, `WORD_COUNT` (six
  BIP-39 English words from 66 bits of BLAKE2s-256).
- **Added:** the NK pairing request: `PAIR_PATTERN`, `MODE_PAIR` (0x03),
  `PAIR_MESSAGE_VERSION`, `PAIR_TIMEOUT_DEFAULT_SECS`,
  `PAIR_TIMEOUT_MAX_SECS`, `PairRequest`, `PairAck`, `PairRefusal`,
  `PairResult`, `PairMessageError`, `PairResponse`, `PairIncoming`,
  `Incoming`, `request_pairing`, `recv_pair_result`, `accept_pair`,
  `accept_incoming`, `send_pair_result`.
- New dependency: `bip39` 3 (no default features, CC0-1.0), under the
  `link` feature.

## flankr-companion 0.3.0 — 2026-10-28 (the commit tagged `flankr-companion-v0.3.0`)

Plan 20261028_01, the six-word pairing step (the 14:37, 14:42 and 14:44 EDT
amendments) and the review's changes (14:37 EDT, item 4). Not strictly
additive:

- **Breaking:** `libflankr_proto` 0.4.3 → 0.5.0.
- **Breaking:** `Event::PairingCode { code, server, confirmation }` replaced
  by `Event::PairingWords { server, address, words: Option<String>,
  fingerprint, expires_in_secs: Option<u16>, fallback:
  Option<DeviceCodeFallback> }`; the six-digit confirmation code is gone.
  `DeviceCodeFallback { code, replace }` added; `replace` says the code must
  be pasted with `flankr pair --replace`.
- **Breaking (behaviour):** `Input::Pair` with a version 3 link sends the NK
  pairing request; the remote, its key and `state.redb` are stored only
  after the daemon's `Added`; a refusal, expiry, dropped connection or
  `Input::CancelPairing` (which closes the request's connection) gives
  `Event::PairFailed` and deletes the new key. A version 2 link, or a daemon
  not reached, uses the device-code fallback.
- **Breaking (behaviour):** a link for the remote being paired keeps the
  pending key and request; a listed remote's new name and addresses are
  saved only after a verified `IK` connection to them (`Event::RemoteUpdated`
  only then, else `Event::PairFailed`); `state.redb` and its directory are
  created 0600/0700, and `state.redb.mismatch-*` files are deleted.
- **Added:** `CHECK_TIMEOUT` (30 s), `RESULT_GRACE` (10 s).

## flankr-audio 0.2.0 — 2026-10-28 (the commit tagged `flankr-audio-v0.2.0`)

- **Breaking**: libmorph 0.4.2 (rev 0b288e8) → 0.5.0 (tag v0.5.0, c9b432d).
  `AudioSession::spawn_morph` (feature `morph`) takes `libmorph::CaptureFormat`
  and returns `libmorph::Sink` and `libmorph::Source` from libmorph 0.5.0,
  which is not semver-compatible with 0.4 (Rule 5.5). No other API change.

## flankr-companion 0.4.0 — 2026-10-28 (the commit tagged `flankr-companion-v0.4.0`)

The settings follow-up (`docs/design/20261024_02_SETTINGS_SCREEN_PLAN.md`,
the living section's 2026-10-28 entries). Not strictly additive:

- **Breaking:** `Input::SetNickname { id, nickname }` sets or clears a
  remote's nickname, kept in the remotes list (`Input` is exhaustive).
- **Breaking:** `Event::PairingWords` gains `fingerprint_hex` (BLAKE2s-256 of
  the daemon's key, 64 hex digits; a field on an exhaustive enum's variant).
- **Added:** `RemoteInfo::fingerprint_hex`, `fingerprint_words`, `nickname`
  and `display_name` (the nickname, or else the base hostname, with `:port`
  only when two listed remotes would otherwise show the same name).
- **Added:** `ServerRecord::nickname`; `Remotes::set_nickname`,
  `Remotes::display_names`; `keys::nickname`, `base_hostname`,
  `fingerprint_hex`, `NICKNAME_MAX` (40).

## libflankr_proto 0.5.1 — 2026-10-28 (the commit tagged `libflankr_proto-v0.5.1`)

Plan 20261028_03 (the session drawer), step 1. Strictly additive:

- **Added:** `AgentInfo::idle_ms: Option<u64>` (milliseconds since the
  session file or any of its subagents' files was last written, on the
  daemon's clock), `AgentInfo::subagents_running: Option<u32>` (subagents
  not marked finished and written within 60 s; absent when the agent's
  reader does not read subagents) and `AgentInfo::summary: Option<String>`
  (the first line of the latest Finished card's spoken summary, redacted, at
  most `TURN_TEXT_MAX` characters). Appended, defaulted when absent and left
  off the wire when `None`, so older lists parse and older clients ignore
  them.

## flankr-companion 0.5.0 — 2026-10-28 (the commit tagged `flankr-companion-v0.5.0`)

Plan 20261028_03 (the session drawer), steps 3 and 4, with the 18:48 and
18:51 EDT amendments. Not strictly additive:

- **Breaking:** `Input` and `Event` are `#[non_exhaustive]`; matches need a
  wildcard arm. Later variants are patch bumps.
- **Breaking:** `Input::SwitchRemote(RemoteId)`, `Input::DrawerShown(bool)`
  and `Input::ToRemote { remote, input }`; `Event::Background { remote,
  event }` carries every event of a remote not in use.
- **Breaking (behaviour):** every listed remote keeps its own link (a
  connection manager); those not in use are in the daemon's background
  mode. `RemoteInfo::online` is now each remote's own link, not only the
  active one's. Switching closes no link.
- **Added:** `DRAWER_LIST_INTERVAL` (3 s): while the drawer shows, the active
  remote's agents are listed at once and every 3 s, also with an agent view
  open.
- **Added:** the `activity` module: `Activity`, `NeedsInput`, `Signals`,
  `activity()`, `short_age()`, `RECENT`, `TOOL_WAIT`, `SUBAGENT_LIVE`.
- **Added:** `State::replay`, `State::leave_foreground`,
  `State::trade_terminals`; `Remotes::info_with`; `Cross::shown`.
- libflankr_proto 0.5.0 → 0.5.1 (semver-compatible; `AgentInfo`'s
  `idle_ms`, `subagents_running`, `summary`).

## libflankr_proto 0.5.2 — 2026-10-28 (the commit tagged `libflankr_proto-v0.5.2`)

Plan 20261028_04 (plugins), step 1. Strictly additive:

- **Added:** `companion::methods::{PLUGIN_CALL, PLUGIN_RESULT, PLUGIN_NOTIFY,
  PLUGIN_SET_ENABLED}` (`plugin.call`, `plugin.result`, `plugin.notify`,
  `plugin.set_enabled`); `PluginCall`, `PluginAccepted`, `PluginResult`,
  `PluginNotify`, `PluginInfo`, `PluginMenuItem`, `PluginSetEnabledParams`,
  `PluginSetEnabledResult`; `PLUGIN_MAX_BYTES` (256 KiB),
  `PLUGIN_NS_MAX_BYTES`, `PLUGIN_METHOD_MAX_BYTES`, `is_plugin_ns()` and
  `is_plugin_method()`; `envelope::codes::{PLUGIN_UNKNOWN (-32030),
  PLUGIN_DISABLED (-32031), PLUGIN_TOO_LARGE (-32032)}`.
- **Added:** `HelloResult::plugins` and `ServerCapabilities::plugins`
  (`Option<Vec<PluginInfo>>`), appended, defaulted when absent and left off
  the wire when `None`, so an older daemon's objects still read (no plugins).

## dev.flankr.plugins.planning 0.1.0 — 2026-10-28 (the commit tagged `dev.flankr.plugins.planning-v0.1.0`)

Plan 20261028_04 (plugins), step 3. The plugin's first release, disabled by
default:

- **Added:** the methods `plans.list {}` → `{schema: 1, root, plans: [...]}`
  and `plans.show {name}` → `{schema: 1, plan: {...}}`, in tpt's schema-1
  shapes (list items: `file`, `base`, `date_from_name`, `nn`, `name`,
  `kind`, `title`, `date`, `status`, `status_base`, `status_by {ref}`,
  `last_amendment`, `readme {row, status, decision}`, `error`; `show` adds
  `covers`, `sources`, `related`, `living_sections`, `extra`, `headings`,
  `amendments [{index, line, timestamp, subject, living_section}]`); the
  errors -32110 (no docs/design plans) and -32111 (no plan of that name).
- **Added:** the menu item `plans` ("Plans in this project", a modal, both
  screens).

## flankr-companion 0.5.1 — 2026-10-28 (the commit tagged `flankr-companion-v0.5.1`)

Plan 20261028_04 (plugins), step 5. Strictly additive (`Input` and `Event`
are `#[non_exhaustive]`):

- **Added:** `Input::PluginCall { ns, id, method, params, session }` (sent as
  `plugin.call`; a call refused at once, offline, malformed, over 256 KiB,
  refused by the daemon or cut off by the connection closing, is answered
  as `Event::PluginResult` with the error) and
  `Input::SetPluginEnabled { ns, enabled }` (`plugin.set_enabled`).
- **Added:** `Event::Plugins(Vec<PluginInfo>)` (after each `hello`, empty
  from an older daemon; on each `server.capabilities` with `plugins`; after
  a toggle is answered or refused; last in `State::replay`),
  `Event::PluginResult(PluginResult)` and `Event::PluginNotify(PluginNotify)`.
- **Added:** `State::plugins()`; `client::plugin_refusal()`: plugin inputs
  for a remote not in use are refused (plugins act on the remote in use
  only).
- libflankr_proto 0.5.1 → 0.5.2 (semver-compatible).

## libflankr_proto 0.5.3 — 2026-10-28 (the commit tagged `libflankr_proto-v0.5.3`)

Plan 20261028_04 (plugins), its 2026-10-28 22:03 EDT amendment (title-bar
icons). Strictly additive:

- **Added:** `PluginMenuItem::icon` (`Option<String>`), appended, defaulted
  when absent and left off the wire when `None`: one of the app's icon
  names (e.g. `"plans"`); an item with an icon is a title-bar icon.
- **Added:** `PluginMenuItem::opens` documents `"menu"` (a popup menu of the
  device half's items, anchored to the title icon); an app that does not
  know a value opens it as `"modal"`.

## dev.flankr.plugins.planning 0.1.1 — 2026-10-28 (the commit tagged `dev.flankr.plugins.planning-v0.1.1`)

Plan 20261028_04 (plugins), its 2026-10-28 22:03 EDT amendment, item 5.
Additive:

- **Changed (additive):** the menu item `plans` ("Plans in this project",
  both screens) gains `icon: "plans"` (☑, a title-bar icon) and
  `opens: "menu"` (a popup of the ten newest plans and All plans…); an app
  without `"menu"` opens it as the modal, as in 0.1.0. Methods unchanged.

## flankr-companion 0.5.2 — 2026-10-29 (the commit tagged `flankr-companion-v0.5.2`)

Plan 20261028_06 (the bottom bar updated), step 2. Strictly additive (a
field appended to `Settings`, which has `Default`):

- **Added:** `Settings::speak_gemini` (`bool`, `true` by default),
  *Speak agent (Gemini) responses*: off, a `turn.say` for the running turn
  still gives `Event::Conversation` (the card shows the line) but no
  `Event::Say`. What is being said is not cut off; `Input::Skip` does that.
  *Speak coding responses* stays `Input::ReadAloud`.

## libflankr_proto 0.5.4 — 2026-10-29 (the commit tagged `libflankr_proto-v0.5.4`)

Plan 20261028_05 (binary transfers), step 1, and its 23:43 EDT amendment,
item 2. Strictly additive:

- **Added:** link kind 2: `link::KIND_BINARY` (0x2), `Kind::Binary`,
  `Message::Binary(Vec<u8>)` (both enums `#[non_exhaustive]`),
  `LinkStream::send_binary` and `LinkWriter::send_binary`; `recv` reads
  kinds 0, 1 and 2, `recv_message` still kind 0 only.
- **Added:** `companion::BlobInfo` (`version`, `namespaces`, `read`,
  `image_max`, `file_max`, `git_max`, `chunk_max`, `images_per_send`;
  `serves()`), and `HelloResult::blob` / `ServerCapabilities::blob`
  (`Option<BlobInfo>`), appended, defaulted when absent and left off the
  wire when `None`.
- **Added:** `AgentsSendParams::parts` (`Vec<SendPart>`), appended,
  defaulted, left off the wire when empty; `common::SendPart`
  (`#[non_exhaustive]`: `Text`, `Image`).
- **Added:** `methods::TERMINAL_PASTE` (`terminal.paste`),
  `TerminalPasteParams`, `TERMINAL_PASTE_TEXT_MAX` (8192),
  `TERMINAL_PASTE_IMAGES_MAX` (4).

## libflankr_blob 0.1.0 — 2026-10-29 (the commit tagged `libflankr_blob-v0.1.0`)

Plan 20261028_05, step 2. New crate: the kind-2 encoding (`BlobMessage`,
`Body`, `Offer`, `Subcommand`, `DecodeError`), `Namespace`, `TransferId`,
`Ids`, `Code` and its 20 codes, the limits of 4.4, the
`Receiving`/`Sending` state machines and `Step`, `ImageType` sniffing,
`GitRequest`/`Rev`, `ReadPattern` and `always_refused` (moved from the
daemon), `sha256`, `hex`, `parse_reference`.

## flankr-companion 0.5.3 — 2026-10-29 (the commit tagged `flankr-companion-v0.5.3`)

Plan 20261028_06 (the bottom bar updated), its 2026-10-29 00:43 EDT
amendment, item 4. Strictly additive (a variant on the `#[non_exhaustive]`
`Input`):

- **Added:** `Input::StopReading`: what is being said stops
  (`Event::StopSpeaking` while speaking), and every reply waiting to be
  read (for its summary or its turn) and every held spoken notice is
  dropped, so nothing follows it. Replies that come after are read as
  usual. `Input::Skip` is unchanged: it stops only the current one.

## flankr-companion 0.5.4 — 2026-10-29 (the commit tagged `flankr-companion-v0.5.4`)

Plan 20261028_05 (binary transfers), step 7, and its 23:43 EDT amendment,
item 2. Strictly additive (`Input` and `Event` are `#[non_exhaustive]`; a
field appended to `CompanionConfig`, which has `new`):

- **Added:** `Input::AttachImage`, `DetachImage`, `RetryImage`,
  `RequestFile`, `RequestGit`, `CancelTransfer`, `TerminalPasteText`,
  `TerminalPasteImages`.
- **Added:** `Event::TransferStarted`, `TransferProgress`, `ImageReady`,
  `FileReady`, `TransferFailed`, `Attachments`, `Blob`.
- **Added:** `State::set_preview_cache`, `blob`, `attachments`, `binary`,
  `binary_written`, `take_binary`; `CompanionConfig::cache_dir`;
  `blob::{Attachment, PreviewCache, PREVIEW_CACHE_MAX, PREVIEW_CACHE_FOLDER,
  token}`.
- Submit sends `agents.send` `parts` when the draft names uploaded images;
  link kind 2 is read and written (two-queue writer).
- Takes libflankr_blob 0.1.0 (new dependency).

## libflankr_proto 0.5.5 — 2026-10-29 (the commit tagged `libflankr_proto-v0.5.5`)

Plan 20261029_01 (choice questions), step 1. Strictly additive:

- **Added:** `PendingQuestion::choices` (`Option<ChoiceSet>`), appended,
  defaulted when absent and left off the wire when `None`; when present,
  `answers` is empty and `text` is the first question's text.
- **Added:** `common::ChoiceSet` (`id`, `questions`, `source`),
  `ChoiceQuestion` (`header`, `text`, `multi`, `other`, `options`) and
  `ChoiceOption` (`label`, `detail`, `preview`), all `#[non_exhaustive]`,
  each with `new` and `within_bounds`; the bounds `CHOICE_QUESTIONS_MAX`
  (4), `CHOICE_OPTIONS_MAX` (8), `CHOICE_HEADER_MAX` (32),
  `CHOICE_LABEL_MAX` (120), `CHOICE_DETAIL_MAX` (400), `CHOICE_PREVIEW_MAX`
  (4000), `CHOICE_PREVIEW_LINES` (60) and `CHOICE_ID_MAX` (128).
- **Added:** `methods::CHOICE_ANSWER` (`choice.answer`, companions only),
  `ChoiceAnswerParams` (`pane_id`, `id`, `answers`), `ChoiceAnswer`
  (`picked`, `other`; `Default`), `ChoiceAnswerResult`
  (`#[non_exhaustive]`, tagged by `status`: `answered`, `mismatch { got }`,
  `no_result`) and `CHOICE_RESULT_WAIT_S` (5).
- **Added:** `envelope::codes::CHOICE_STALE` (-32040),
  `CHOICE_UNSUPPORTED` (-32041) and `SCREEN_MISMATCH` (-32042);
  `codes::ALL` is unchanged.

## flankr-companion 0.5.5 — 2026-10-29 (the commit tagged `flankr-companion-v0.5.5`)

Plan 20261029_01 (choice questions), step 5. Strictly additive (a field
appended to `AgentCard`; a variant each on the `#[non_exhaustive]` `Input`
and `Event`):

- **Added:** `AgentCard::choices` (`Option<ChoiceSet>`): a live Question
  card's choices, from its pending question, while its text is that
  question's; `None` for every other card and from an older daemon.
- **Added:** `Input::Choose { id, answers }`: `choice.answer` for the open
  view's pane; one at a time.
- **Added:** `Event::ChoiceAnswered { id, pane_id, outcome, got, code }`:
  `answered` (the card goes at once), `mismatch` (`got`: what the agent
  recorded), `no_result`, or `failed` (`got`: the reason; `code`: the
  daemon's error code when it gave one), also for a closed link or no
  answer in `CHOICE_ANSWER_WAIT`.
- **Added:** `client::CHOICE_ANSWER_WAIT` (20 s).
- Takes libflankr_proto 0.5.5.

## libflankr_proto 0.5.6 — 2026-10-29 (the commit tagged `libflankr_proto-v0.5.6`)

Plan 20261023_07 (subagents), step 2. Strictly additive (fields appended;
defaulted when absent; left off the wire when empty or `None`):

- **Added:** `AgentInfo::children` (`Vec<ChildInfo>`): at most
  `CHILDREN_MAX` (16), running first, then finished, newest first within
  each.
- **Added:** `common::ChildInfo` (`id`, `short`, `description`, `kind`,
  `background`, `finished`, `started`, `started_by`, `turn`; `Default`).
- **Added:** `child: Option<String>` on `SessionPeekParams`,
  `SpeechSummarizeParams` and `SessionSubscribeParams`; without it the main
  session is read, as before; an unknown child is `UNKNOWN_AGENT`.

## flankr-companion 0.5.6 — 2026-10-29 (the commit tagged `flankr-companion-v0.5.6`)

Plan 20261023_07 (subagents), step 4. Strictly additive (variants on the
`#[non_exhaustive]` `Input`; fields appended to `Event::AgentView`):

- **Added:** `Input::OpenChild(String)` and `Input::CloseChild` (back to the
  parent).
- **Added:** `Event::AgentView::child` (`Option<String>`) and
  `Event::AgentView::children` (`Vec<ChildInfo>`).
- Takes libflankr_proto 0.5.6.

## dev.flankr.plugins.planning 0.1.2 — 2026-10-29 (the commit tagged `dev.flankr.plugins.planning-v0.1.2`)

Plan 20261028_04 (plugins), its 2026-10-29 02:10 EDT amendment, item 6.
Additive:

- **Added:** two read-only general agent tools. `planning_plans_list {}`:
  the plans and specs in docs/design, newest first by last update, each
  with its name, NN, date, title, abbreviated status (Draft, Hold,
  InImpl, Impl, Succd, Rtrd) and update time. `planning_plan_show
  { name }`: one plan's front matter, covers and amendments, as
  `plans.show` gives them. Offered while the plugin is enabled and
  `agent_tools` is not `false`. Methods and the menu unchanged.

## flankr-companion 0.5.7 — 2026-10-29 (the commit tagged `flankr-companion-v0.5.7`)

Plan 20261028_06 (bottom bar), its 2026-10-29 15:09 EDT amendment, item 5.
Strictly additive (a variant on the `#[non_exhaustive]` `Input`):

- **Added:** `Input::ContinueByVoice`: the typed prompt open (the message
  or Gemini's) goes on in voice mode, its text kept as its first part, and
  `Event::Arm` is sent. Nothing changes with the microphone setting off or
  no typed prompt open.

## flankr-companion 0.5.8 — 2026-10-30 (the commit tagged `flankr-companion-v0.5.8`)

Plan 20261028_03 (session drawer), its 2026-10-30 13:15 EDT amendment.
Strictly additive:

- **Added:** `State::restore_agents(Vec<AgentInfo>)`: a list kept from
  an earlier run is given as `Event::Agents` until the daemon lists;
  nothing once it has.
- **Added:** `State::take_new_list()`: the agent list, once, after the
  daemon gives one that differs from what showed.
- **Added:** `RemoteState::agents()` and `RemoteState::set_agents(&[AgentInfo])`:
  the remote's last agent list, kept in its `state.redb` (an `agents`
  table).

## flankr-companion 0.6.0 — 2026-10-30 (the commit tagged `flankr-companion-v0.6.0`)

Plan 20261023_02 (dictated messages), its 2026-10-30 13:37 EDT amendment.
Not strictly additive: no API item changes, but when `State` gives
`Event::Say` does (Rule 5.4, behaviour a caller can observe):

- **Breaking (behaviour):** while a voice prompt is collecting (a dictated
  message, or Gemini's prompt, in `PromptMode::Voice`), replies read aloud,
  the daemon's notices, `turn.say` lines and a tapped turn's "stopped"
  sentence are held in the notice queue (cap 8, the oldest dropped) and
  given as `Event::Say`, in order, once the prompt is submitted, cleared or
  closed, under the queue's usual rules. The prompt's own speech (read-back,
  "The message is empty/full.", refusals, a failed send), confirmation
  questions and `Input::Replay` are said at once, as before.
- **Breaking (behaviour):** `Input::StartDictation`, a voice
  `Input::StartGeneralAgentPrompt`, `Input::ContinueByVoice` and a
  suggestion that starts a message give `Event::StopSpeaking` before
  `Event::Arm` while speech plays.

## libflankr_proto 0.5.7 — 2026-10-30 (the commit tagged `libflankr_proto-v0.5.7`)

Plan 20261023_05 (spoken summaries), its 2026-10-30 13:52 EDT amendment,
item 2. Strictly additive:

- **Added:** `methods::SPEECH_CATCH_UP` (`speech.catch_up`), companions
  only: one spoken catch-up for the speech held during a voice input,
  offered while the daemon has a spoken summaries model (`LlmInfo::summaries`)
  and under the same `client.options` (`spoken_output`) as
  `speech.summarize`.
- **Added:** `common::SpeechCatchUpParams` (`held`, `said`),
  `common::HeldSpeech` (`pane_id`, `ts`, `text`), `common::SaidInput`
  (`text`, `pane_id`) and `common::SpeechCatchUpResult` (`summary`); each
  `Default`, optional fields defaulted when absent and left off the wire
  when `None`.

## flankr-companion 0.7.0 — 2026-10-30 (the commit tagged `flankr-companion-v0.7.0`)

Plan 20261023_02 (dictated messages), its 2026-10-30 13:52 EDT amendment.
Not strictly additive: when and what `State` gives as `Event::Say` after
a voice input changes (Rule 5.4, behaviour a caller can observe):

- **Breaking (behaviour):** when a voice prompt ends (submitted, cleared
  or closed) with speech held, `State` sends one `speech.catch_up` with
  the held items, oldest first (a reply read aloud named by its pane and
  `ts`, a notice by its pane), and what was said (the message as sent and
  its target pane, or Gemini's prompt; none when cancelled or cleared).
  Its summary is given as one `Event::Say` in place of the held items,
  under the queue's usual rules. While it is made the held items stay
  held, and speech that arrives meanwhile waits behind it, joining the
  next voice input's catch-up if one starts. The held items are given as
  they are, as in 0.6.0, when read aloud is off, the daemon makes no
  summaries (`LlmInfo::summaries`), the client is offline, the request is
  refused or fails, the answer has no `summary`, the link closes, or no
  answer comes in `CATCH_UP_WAIT`. Nothing held asks nothing; *Stop
  reading* and *All sound* off drop a catch-up being made.
- **Changed:** `State::held_notices()` also counts the items a catch-up is
  being made for.
- **Added:** `client::CATCH_UP_WAIT` (8 s).
- libflankr_proto 0.5.6 → 0.5.7 (semver-compatible).

## flankr-speech 0.1.1 — 2026-10-30 (the commit tagged `flankr-speech-v0.1.1`)

A fix, with no public API change (the owner's report of 2026-10-30 15:12
EDT, "tapped the record button and got no response"). The crate's first
entry here: 0.1.0 is the version it was introduced at, not separately
tagged.

- **Fixed:** `read_aloud` and `complexity` no longer panic on a word
  ending in a character of more than one byte (`—`, `…`, `→`, `✓`): the
  check for an attached `am`/`pm` split such a word inside that
  character. The word is now left as it is. The daemon's
  `speech.summarize` task and the companion client's own reading of a
  reply, when no summary came, both panicked on such a reply; the client's
  panic ended its `net` thread.

## flankr-companion 0.7.1 — 2026-10-30 (the commit tagged `flankr-companion-v0.7.1`)

Plan 20261023_02 (dictated messages), its 2026-10-30 15:10 EDT amendment.
Strictly additive: both variants are on `#[non_exhaustive]` enums, and a
caller that gives neither sees no change.

- **Added:** `Event::CatchUp { text }`: when a voice input's catch-up
  comes, its summary (trimmed) is given at once for the app's *While you
  spoke* card, beside the `Event::Say` of the same text that follows in
  the queue's turn. Never given for the fallback (none made, refused,
  failed, late, or the link closed).
- **Added:** `Input::Muted(bool)`: the app's mute. Muted, no reply is read
  aloud and no Gemini line is spoken, except during voice input, where
  they are held as unmuted so its catch-up is still asked for. With it,
  the app gives `Input::ReadAloud` and `Settings::speak_gemini` as they
  are, not turned off for mute. Not muted until given.

## flankr-companion 0.7.2 — 2026-10-30 (the commit tagged `flankr-companion-v0.7.2`)

Plan 20261022_03 (harness protocol), living section L3, the 2026-10-30
15:20 EDT amendment, item 5. Strictly additive: the variant is on the
`#[non_exhaustive]` `Input`, the new enum is itself `#[non_exhaustive]`,
and a caller that gives neither sees no change.

- **Added:** `Input::DropSpeech(SpeechOf)`: a card dismissed on the phone
  drops its speech waiting to be said, and stops it if it is being said;
  other speech is left as it is.
- **Added:** `SpeechOf`, whose speech that is: `Card(Serial)`, the open
  view's card at that section serial (the replies on its line, waiting to
  be summarized, read aloud or held for a catch-up), or `CatchUp`, the
  catch-up last given as `Event::CatchUp`.

## flankr-companion 0.7.3 — 2026-10-30 (the commit tagged `flankr-companion-v0.7.3`)

Plan 20261023_03 (session subscriptions) and plan 20261024_02 (the
settings screen), their 2026-10-30 15:20 EDT amendments: the last view
cached, shown at start and refreshed on connect, and *At startup*'s last
session. Additive: the new fields are appended to a struct
(`RemoteInfo`) and to a variant of the `#[non_exhaustive]` `Event`, which
the owner's ruling of 2026-10-23 counts as additive ("appending to a
struct is additive"); a pattern that names every field of
`Event::AgentView` without `..` has to name the two new ones.

- **Added:** `State::restore_view(KeptView)`: a session's view kept from
  an earlier run goes into the cache of closed views; opening its pane
  (`Input::OpenAgent`), even offline, shows it at once. Once online its
  subscription resumes where the kept view ends and deliveries merge in
  by serial. Gives `Event::Cache` when the cache's size changed.
- **Added:** `Event::AgentView::cached`: the view shows what was kept,
  and no delivery has come since; the first one clears it.
- **Added:** `Event::AgentView::ended`: the restored session is gone (no
  longer in the daemon's agent list, or its subscription said there is
  no session); the view holds nothing. A view opened as before is never
  `ended`.
- **Added:** `State::take_kept_view()`: once, the view to keep, after the
  agent view closed or `Input::Background(true)` came with it open: its
  outline and the sections of the last screenful and a screenful either
  side (the newest without a window), at most `KEPT_SECTIONS` (200) or
  `KEPT_BYTES` (512 KiB) of section JSON. None for a subagent's view or
  an ended one.
- **Added:** `State::take_last_session()`: once, the last session's
  change: `Some(Some(pane))` when a view opens or the app goes to the
  background with it open, `Some(None)` on `Input::CloseAgent`.
- **Added:** `State::lists(pane_id)`: whether the agent list as last
  known has the pane.
- **Added:** `KeptView` (with `pane_id()`, `session_id()`, `kept_at()`,
  `sections()`, `set_kept_at()`), `KEPT_SECTIONS`, `KEPT_BYTES`, and
  `LastSession { pane_id, shown }`.
- **Added:** `RemoteState::view()`, `set_view()`, `last_session()` and
  `set_last_session()`: `state.redb`'s new `view` table (one entry,
  replaced each time) and `last_session` table (deleted with `None`).
- **Added:** `RemoteInfo::last_session`: the remote's last open session
  from its `state.redb`, while its pane is in the remote's agent list as
  last known. The `net` thread keeps both tables as the view opens,
  closes and goes to the background, and gives `Event::Remotes` when a
  last session changes.

## libflankr_proto 0.5.8 — 2026-10-30 (the commit tagged `libflankr_proto-v0.5.8`)

Plan 20261029_01 (choice questions), its 2026-10-30 16:42 EDT amendment,
item 1. Strictly additive:

- **Added:** `methods::CHOICE_CANCEL` (`choice.cancel`), companions only,
  offered as `choice.answer` is: cancels the pane's open choice question,
  as the agent's own dismiss does.
- **Added:** `common::ChoiceCancelParams` (`id`, the question's
  `ChoiceSet::id`, and `pane_id`) and `common::ChoiceCancelResult`
  (`cancelled`: false when the agent's screen did not show the question
  and nothing was sent).

## flankr-companion 0.7.4 — 2026-10-30 (the commit tagged `flankr-companion-v0.7.4`)

Plan 20261029_01 (choice questions), its 2026-10-30 16:42 EDT amendment,
item 3. Strictly additive: the variant is on the `#[non_exhaustive]`
`Input`, and the new outcomes come only after it.

- **Added:** `Input::CancelChoice { id }`: `choice.cancel` for the open
  view's pane, refused here as `Input::Choose` is (no view, a subagent's
  view, offline, or a choice request already on its way), one choice
  request at a time with it.
- **Added:** `Event::ChoiceAnswered`'s outcomes for a cancel: `cancelled`,
  the question then ended as the agent's own dismiss ends it (its live
  card goes at once), and `not_cancelled`, with `got` empty when the
  agent's screen did not show the question, or the reason and the
  daemon's `code` when the request did not go through.

## libflankr_proto 0.5.9 — 2026-10-30 (the commit tagged `libflankr_proto-v0.5.9`)

Plan 20261024_03 (the general agent chat), its 2026-10-30 22:08 EDT
amendment, item 4. Strictly additive:

- **Added:** `companion::methods::TURN_PROGRESS` (`turn.progress`), a
  notification from the daemon while a turn runs.
- **Added:** `companion::TurnProgress` (`turn_id`; `tool`, the tool the
  engine is calling, empty once it returned and the engine thinks again;
  `label`, its plain name to show, e.g. "Looking at recent commits…").

## flankr-companion 0.7.5 — 2026-10-30 (the commit tagged `flankr-companion-v0.7.5`)

Plan 20261024_03 (the general agent chat), its 2026-10-30 22:08 EDT
amendment, item 3. Strictly additive: the variants are on the
`#[non_exhaustive]` `Event`, and libflankr_proto 0.5.8 → 0.5.9 is
semver-compatible.

- **Added:** `Event::TurnStarted { turn_id }`, given as each
  `turn.start` is sent, before the user's `Event::Conversation` line.
- **Added:** `Event::TurnProgress { label: Option<String> }`, from
  `turn.progress` for the running turn not tapped to interrupt:
  `Some(label)` while Gemini runs a tool ("Working…" when the daemon
  gave none), `None` once it is thinking again. Never spoken.

## libflankr_proto 0.5.10 — 2026-10-30 (the commit tagged `libflankr_proto-v0.5.10`)

Plan 20261027_04 (the general agent's planning tools), its 2026-10-30
22:50 EDT amendment, item 17. Strictly additive (a field appended to a
struct, absent on the wire when `None`):

- **Added:** `companion::ConfirmRequested::turn_id` (`Option<u64>`): the
  Gemini turn that opened the confirmation, as `turn.start`'s `turn_id`;
  `None` for a dictated message and for other principals'
  confirmations.

## flankr-companion 0.8.0 — 2026-10-30 (the commit tagged `flankr-companion-v0.8.0`)

Plan 20261027_04 (the general agent's planning tools), its 2026-10-30
22:50 EDT amendment, items 19 to 21. Not strictly additive: no API item
changes, but which inputs answer a confirmation, when a turn is
interrupted and what `State` gives on a resolution do (Rule 5.4,
behaviour a caller can observe). Takes libflankr_proto 0.5.10
(semver-compatible).

- **Breaking (behaviour):** a confirmation whose `confirm.requested` has
  a `turn_id` (opened by a Gemini turn) is answered only by
  `Input::Answer`, `Input::Approve` or `Input::Deny`, an
  `Input::Utterance` with no prompt open, or one in Gemini's voice prompt
  (`Input::StartGeneralAgentPrompt(PromptMode::Voice)`). There
  "approve"/"approved" approves and "deny" denies, either closing the
  prompt; other words deny and stay as the prompt's text. An utterance
  in a message prompt or a typed prompt is that prompt's text and leaves
  the confirmation queued. Other confirmations are answered as before.
- **Breaking (behaviour):** while such a confirmation is queued,
  `Input::StartGeneralAgentPrompt` sends no `turn.interrupt`, and a typed
  Gemini prompt's `Input::Submit` is started as a turn only once the
  running turn ends.
- **Breaking (behaviour):** such a confirmation counts as using its
  pane's session, so its other-session approval card is given even when
  that session was not used within the hour.
- **Breaking (behaviour):** when such a confirmation resolves `denied`,
  `expired`, `cancelled` or `failed`, `State` also gives
  `Event::Conversation { speaker: Speaker::Gemini, text: "Not sent:
  <outcome>." }`, never as `Event::Say`.

## flankr-audio 0.3.0 — 2026-10-30 (the commit tagged `flankr-audio-v0.3.0`)

- **Breaking**: flankr-companion 0.3.0 → 0.8.0 (Rule 5.5). flankr-audio's
  public API carries `flankr_companion::Event` and `flankr_companion::Input`
  (the pump's events and the inputs it gives for `Companion::send`), and
  flankr-companion's minor versions 0.4.0 through 0.8.0 are not
  semver-compatible with 0.3. flankr-audio 0.2.0 took the earlier ones
  without its own bump; this one catches up. No other API change.

## flankr-daemon 0.1.0 — 2026-11-02 (the commit tagged `flankr-daemon-v0.1.0`)

Plan 20261102_01 (the daemon in the background), step 1. The crate's
first release:

- **Added:** `Detached` (`program`, `args`, `working_dir`, `env`, `log`,
  `label`), `Started` (`Launchd { label }`, `Direct { pid }`),
  `start(&Detached) -> io::Result<Started>` and
  `leave_job() -> io::Result<()>`. On macOS, with a GUI domain and not
  over SSH, `start` submits the program as a one-shot job in
  `gui/<uid>` (its label `<label>.<unix ms>`, the environment exactly
  `env` plus `FLANKR_DAEMON_LEAVE_JOB=1`); otherwise, or when the job
  cannot be submitted or a value cannot be written to the property list,
  it spawns the program in a new session with stdin from `/dev/null` and
  stdout and stderr appended to `log`. `leave_job` does nothing without
  the marker; with it, the program forks into a new session and the
  job's process exits.

## flankr-companion 0.8.1 — 2026-11-03 (the commit tagged `flankr-companion-v0.8.1`)

Plan 20261028_01 (several remotes), its 2026-11-03 00:07 EST amendment.
A behaviour change a caller can observe, which Rule 5.4 would make 0.9.0;
kept in the 0.8 series on the owner's instruction (2026-11-03: "keep the
same version series, we don't need to bump it that much while we work
this out"; `CHANGES.md`, the 2026-11-03 entry). So flankr-audio, which
carries `Event`, takes it without a bump of its own.

- **Added:** `CompanionConfig::loopback_pairing` (`true` from
  `CompanionConfig::new`). Off, a pairing link's loopback addresses
  (127.0.0.0/8, `::1`, `localhost`) are dropped before anything is done
  with it.
- **Added:** `Event::PairLocalOnly { server }`: with `loopback_pairing`
  off, a link whose every address is a loopback one is refused without
  connecting or making a key.
- **Added:** `Event::PairUnreachable { server, addresses }`: a pairing
  request that opened no TCP connection to any of the link's addresses
  ends with its key deleted.
- **Added:** `scan::is_loopback` and `scan::Pairing::without_loopback`.
- **Breaking (behaviour):** a pairing request that opened no TCP
  connection to any address no longer falls back to the device code
  (`Event::PairingWords` with `fallback`); it gives
  `Event::PairUnreachable`. The fallback stays for a request an address
  took but no daemon answered, and for a version 2 link.

## flankr-companion 0.8.2 — 2026-11-03 (the commit tagged `flankr-companion-v0.8.2`)

Plan 20261028_06 (the bottom bar), its 2026-11-03 13:27 EST amendment, and
plan 20261027_03 (the prompt card), its 13:28 EST amendment, for the
owner's reports of 13:05 and 13:06 EST. Behaviour a caller can observe
changes, which Rule 5.4 would make 0.9.0; kept in the 0.8 series on the
owner's instruction to keep the same version series, as for 0.8.1.

- **Added:** `Input::ContinueByKeyboard`: the voice prompt open (the
  message or Gemini's), still collecting, goes on in keyboard mode with
  what was said as its text and no silence countdown; nothing with no
  voice prompt open.
- **Changed (behaviour):** a turn's end no longer closes Gemini's prompt
  (`Event::Dictation` off); the prompt open then stays with its text.
- **Changed (behaviour):** a typed prompt is never submitted by the
  dictation silence, and an utterance added to it does not arm the gate
  again (no `Event::Arm`).
- **Changed (behaviour):** `Input::StartDictation` while a typed message
  is open and collecting goes on by voice with its text kept, as
  `Input::ContinueByVoice` does, in place of starting an empty message.

## libflankr_term 0.1.2 — 2026-11-03 (the commit tagged `libflankr_term-v0.1.2`)

Additive (a new type, appended fields and new functions, by the owner's
ruling that appending to a struct is additive; plan 20261103_01,
decision 3):

- **Added:** `RowSpan { first, last }`, a span of rows, both included,
  with `RowSpan::contains(row)`.
- **Added:** `Grid::input_rows: Option<RowSpan>` (appended,
  `serde(default)`), the rows of the agent's input bar. `Grid::from_lines`,
  and so `parse_ansi`, give `None`.
- **Added:** `Frame::input_rows: Option<RowSpan>` (appended,
  `serde(default)`), written by `Frame::encode` as a 5-byte trailer after
  the rows and the cursor trailer when `Some` (`u8 2, u16 first, u16
  last`) and read by `Frame::decode` when present, refused as
  `DecodeError::TrailingBytes` unless `first <= last < rows`. 0.1.1 bytes
  decode unchanged.
- **Added:** `Frame::encode_for(cursor, input_rows)` and
  `Frame::encoded_len_for(cursor, input_rows)`; `INPUT_ROWS_TRAILER_LEN`
  (5). `Frame::encode_with(cursor)` is unchanged, the 0.1.1 encoding,
  without the input rows trailer, for a phone that did not ask for it.
- **Added:** `Screen::input_rows()`, the newest frame's input rows, and
  `Mirror::last_sent()`, the grid last sent.
- `Mirror` carries a grid's input rows in every frame made from it, and a
  grid that differs from the last only in them makes a frame with no
  rows.

## libflankr_proto 0.5.11 — 2026-11-03 (the commit tagged `libflankr_proto-v0.5.11`)

Additive (a new method and its types, and appended fields, by the
owner's ruling that appending to a struct is additive; plan 20261103_01,
decisions 1, 3 and 5.2):

- **Added:** `TerminalOpenParams::input_rows: bool` (appended, default
  false, not written when false): the phone reads libflankr_term 0.1.2's
  input rows trailer, so the daemon finds the agent's input bar and
  writes it on the terminal's frames.
- **Added:** `TerminalOpenResult::input: Option<bool>` (appended, default
  `None`, not written when `None`): whether the pane takes typing once
  armed, by the daemon's gates. An older daemon sends none.
- **Added:** `common::methods::TERMINAL_CHOICE_TAP`
  (`terminal.choice_tap`), `TerminalChoiceTapParams { terminal_id, row }`
  and `TerminalChoiceTapResult { question, option, label }`: a tap on a
  choice question's option in the terminal, picked by the agent's keys;
  `NOT_PERMITTED` when the row is no option. Gated as `terminal.input` is.

## flankr-companion 0.8.3 — 2026-11-03 (the commit tagged `flankr-companion-v0.8.3`)

Plan 20261103_01 (terminal taps and shell panes), decisions 1, 2, 3 and
5.2. A behaviour change a caller can observe (keys into an unarmed
terminal), which Rule 5.4 would make 0.9.0; kept in the 0.8 series on
the owner's instruction "keep the same version series" (`CHANGES.md`,
the 2026-11-03 entries). It takes libflankr_proto 0.5.11 and
libflankr_term 0.1.2, both additive.

- **Added:** `Input::TerminalChoiceTap { session, row }` and
  `Companion::terminal_choice_tap(session, row)`: `terminal.choice_tap`,
  arming first; one in flight, a newer tap replacing one that waits; a
  refusal (the row is no option) is logged, not an `Event::Error`.
- **Added:** `TerminalStatus::input: bool` (appended): the terminal is
  open and takes typing once armed, from `TerminalInfo::input` and the
  `terminal.open` answer's `input`.
- **Added:** `RowSpan` re-exported from libflankr_term; `terminal.open`
  asks for the input rows trailer (`input_rows: true`), so
  `Screen::input_rows()` has the agent's input bar.
- **Changed (behaviour):** `Input::TerminalKeys` and the terminal paste
  into an open terminal that takes typing but is not armed arm it first
  (`terminal.input_arm`) and go once the arm is answered; a refused arm
  drops them. Before, they were refused with an `Event::Error`. Keys into
  a terminal that does not take typing, or is not open, are still
  refused.

## libflankr_proto 0.5.12 — 2026-11-03 (the commit tagged `libflankr_proto-v0.5.12`)

Additive (appended fields, by the owner's ruling that appending to a
struct is additive; plan 20261103_02, decision 1):

- **Added:** `AgentInfo::workspace_label: Option<String>` (appended,
  default `None`, not written when `None`): the pane's workspace's label
  as herdr gives it, absent when the workspace has none. Unlike
  `project`, never the cwd's basename.
- **Added:** `AgentInfo::workspace_number: Option<u32>` (appended,
  default `None`, not written when `None`): herdr's workspace number, its
  place in herdr's sidebar. An older daemon sends neither.

## flankr-companion 0.8.4 — 2026-11-03 (the commit tagged `flankr-companion-v0.8.4`)

Additive (a variant of the non-exhaustive `Input`, an appended field and
new methods; plan 20261103_02, decision 3.4). It takes libflankr_proto
0.5.12, additive.

- **Added:** `Input::SetCollapsedWorkspaces { id, workspaces }`: the
  workspaces whose drawer groups are collapsed on remote `id`, by
  workspace id; the `net` thread keeps them in the remote's `state.redb`
  and gives `Event::Remotes`. Ignored for a remote with no link.
- **Added:** `RemoteInfo::collapsed_workspaces: Vec<String>` (appended):
  those workspaces as kept, read from `state.redb` when the remote's link
  is made; empty from `Remotes::info_with`.
- **Added:** `RemoteState::collapsed_workspaces()` and
  `RemoteState::set_collapsed_workspaces(&[String])`: the `drawer`
  table's `collapsed` entry, a JSON list; an empty list deletes it.

## libflankr_proto 0.5.13 — 2026-11-11 (the commit tagged `libflankr_proto-v0.5.13`)

Additive (an appended field, by the owner's ruling that appending to a
struct is additive; plan 20261023_03, the 2026-11-11 16:27 EST
amendment, item 1):

- **Added:** `SessionDelivery::thinking: bool` (appended, default
  `false`, not written when `false`): the session's agent is thinking,
  its turn's newest entry a thinking block with no text, tool call or
  question after it. Unlike `status`, every delivery carries it as it
  stands, so a delivery without it says the agent is not thinking. The
  thinking text is never sent. An older daemon never sends it.

## flankr-companion 0.8.5 — 2026-11-11 (the commit tagged `flankr-companion-v0.8.5`)

Additive (a field appended to a variant of the `#[non_exhaustive]`
`Event`, by the owner's ruling that appending is additive; plan
20261023_03, the 2026-11-11 16:27 EST amendment). A pattern that names
every field of `Event::AgentView` without `..` has to name the new one.
It takes libflankr_proto 0.5.13, additive.

- **Added:** `Event::AgentView::thinking: bool`: the agent is thinking,
  as the view's last `session.delivery` said (`SessionDelivery::thinking`);
  the view is given again when it changes. Never kept: `false` for a view
  with no session, restored from the cache, parked, or whose
  subscription went with its connection.

## libherdr 0.3.2 — 2026-11-12 (the commit tagged `libherdr-v0.3.2`)

Strictly additive (new functions and types; plan 20261112_02, step 6):
herdr's `worktree.*` API, sent as JSON-RPC through
`HerdrRequest::Custom`, so `HerdrRequest` gains no variant.

- **Added:**
  - the module `worktrees`, re-exported from the crate root:
    `WorktreeCreate { workspace_id, cwd, branch, base, path, label, focus }`
    and `WorktreeOpen { workspace_id, cwd, path, branch, label, focus }`
    (each `Default`; `None` fields are not sent), `WorktreeInfo`,
    `WorktreeSource` and `WorktreeList { source, worktrees }` with
    `WorktreeList::from_reply(&Value)`;
  - `HerdrRequest::worktree_list(workspace_id, cwd)`,
    `HerdrRequest::worktree_create(&WorktreeCreate)`,
    `HerdrRequest::worktree_open(&WorktreeOpen)` and
    `HerdrRequest::worktree_remove(workspace_id, force)`;
  - `HerdrClient::worktree_list`, `worktree_create`, `worktree_open` and
    `worktree_remove`, each returning herdr's JSON.

## dev.flankr.plugins.policy 0.1.0 — 2026-11-12 (the commit tagged `dev.flankr.plugins.policy-v0.1.0`)

Plan 20261112_02 (plan policy agent), steps 1 to 7, with its amendments
and the owner's rulings of 2026-11-12. The plugin's first release,
disabled by default (before it, its version was the git hash `4703cb8`):

- **Added:** the methods `state {}` → `{paused, sessions: [{pane_id,
  agent, project, plan, last_decision, blocked, question}]}`; `pause
  {paused}`; `stop {pane_id}`; `plans {}` → `{plans: [row]}`, newest
  first, each row `{path, base, title, status, status_allows, armed,
  approved, approved_at, approved_by, changed_since_approval,
  autocontinue, started_at, pane_id, steps: [{n, title}],
  continues_used, blocked, question}`; `build {path, pane_id?}`,
  `task_enable {path}`, `task_disable {path}` and `task_remove {path}`,
  each → the plan's row; `worktree_create {path, pane_id?}` →
  `{worktree_path, branch}`. All but `state` and `plans` need a principal
  that may approve (`NOT_PERMITTED`). Errors -32120 (no task store),
  -32121 (no plan at the path), -32122 (no task, or its status does not
  allow work) and -32123 (herdr made no worktree).
- **Added:** the notifications `decision` (`{pane_id, agent, project,
  plan, plan_title, step, decision, reason, rule, summary_serial,
  confirm_id, worktree, at}`), `approval` (a plan's row) and `state` (as
  the `state` result), to every phone while the plugin is enabled.
- **Added:** the menu item `policy` ("Plan policy", a popup menu, both
  screens); the read patterns `docs/design/*.md`, `AGENTS.md` and
  `CLAUDE.md`; the command `worktree_list` (`git worktree list
  --porcelain`); no general agent tools.

## flankr-companion 0.8.6 — 2026-11-12 (the commit tagged `flankr-companion-v0.8.6`)

Plan 20261112_02 (plan policy agent), step 8. Strictly additive (a new
module):

- **Added:** the module `policy`: `NS`, `PRINCIPAL_ID`, the call names in
  `policy::methods` and the notice names in `policy::notices`;
  `PolicyStep`, `PolicyPlan`, `PolicyDecision` (with `line()`, the
  Finished card's policy line), `PolicySession`, `PolicyState`,
  `PolicyPlans` and `PolicyWorktree`, serialised to and from the plugin's
  JSON with every field defaulted; the `#[non_exhaustive]`
  `PolicyNotice { Decision, Approval, State }` with
  `PolicyNotice::of(&PluginNotify)`; `plan_params(path, pane_id)`.

## libflankr_proto 0.5.14 — 2026-11-12 (the commit tagged `libflankr_proto-v0.5.14`)

Strictly additive (fields appended to structs, by the owner's ruling
that appending is additive, and a new struct; plan 20261112_03, the
21:58 EST amendment, items 4 and 7). A literal of `AgentInfo` or
`ConfirmRequested` that names every field has to name the new one.

- **Added:** `common::WorktreeInfo { path, branch, label, is_detached,
  is_prunable, open_workspace_id }`, each but `path` optional and left
  off the wire when unset; `AgentInfo::worktree: Option<WorktreeInfo>`,
  the herdr worktree the pane's cwd lies in, absent for a main checkout
  or from an older daemon; `ConfirmRequested::at: Option<String>`, when
  the confirmation was asked for, RFC 3339 on the daemon's clock.

## dev.flankr.plugins.policy 0.1.1 — 2026-11-12 (the commit tagged `dev.flankr.plugins.policy-v0.1.1`)

Plan 20261112_03 (active plans home view), step 1. Strictly additive:

- **Added:** the method `overview {}` → `{plans: [{path, title, status,
  armed, approved, task, autocontinue, steps_total, current_step,
  agents: [{pane_id, linked_by, worktree {path, branch, label},
  last_decision}]}], unlinked: [pane_id], paused}`: plans with a task
  first, then the rest, each newest path first; `linked_by` is an open
  set (`pinned`, `reply_path`, `summary_title`, `worktree_branch`,
  `gemini`); open to any paired principal.
- **Added:** the notification `overview`, the same body, at most one per
  500 ms after any `state`, `approval` or `decision`, and after a pane's
  link changes.

## flankr-companion 0.8.7 — 2026-11-12 (the commit tagged `flankr-companion-v0.8.7`)

Plan 20261112_03 (active plans home view), step 2. Strictly additive (new
types, a variant on the `#[non_exhaustive]` `PolicyNotice`). It takes
libflankr_proto 0.5.14, additive.

- **Added:** `policy::PolicyOverview { plans, unlinked, paused }`,
  `PolicyPlanGroup` (a plan's row with `task`, `autocontinue`,
  `steps_total`, `current_step` and `agents`), `PolicyAgentLink`
  (`linked_by` an open string), `PolicyWorktreeRef`, read with unknown
  fields ignored; `PolicyOverview::join(&[AgentInfo]) -> Vec<PlanGroup>`,
  each plan's listed panes and last **Not on a plan** (`plan: None`):
  the unlinked and any agent pane the daemon did not mention, no shells;
  `PolicyNotice::Overview`; `methods::OVERVIEW` and `notices::OVERVIEW`.

## libflankr_proto 0.5.15 — 2026-11-12 (the commit tagged `libflankr_proto-v0.5.15`)

Strictly additive (a field appended, by the owner's ruling that appending
is additive; plan 20261112_03, the 21:58 EST amendment, item 7). A
literal that names every field has to name the new one.

- **Added:** `companion::ConfirmRequested::at: Option<String>`, when the
  daemon announced the confirmation, RFC 3339 on its clock; absent from
  an older daemon and left off the wire when unset.

## flankr-companion 0.8.8 — 2026-11-12 (the commit tagged `flankr-companion-v0.8.8`)

Additive (fields appended to a variant of the `#[non_exhaustive]`
`Event`, by the owner's ruling that appending is additive; plan
20261112_03, the 21:58 EST amendment, item 7, and 2.4's confirmation
rows). A pattern that names every field of `Event::Confirm` without `..`
has to name the new ones. It takes libflankr_proto 0.5.15, additive.

- **Added:** `Event::Confirm::pane_id` (a handle), `requested_by` (a
  device's principal, or `plugin:policy`) and `at` (`Option<String>`,
  when the daemon announced it).

## flankr-companion 0.8.9 — 2026-11-12 (the commit tagged `flankr-companion-v0.8.9`)

Strictly additive (variants on the `#[non_exhaustive]` `Input`, a new
function; plan 20261112_03, 2.4 and the 22:21 EST amendment):

- **Added:** `Input::RespondTo { pane_id, response }`: Yes, No (answering
  the pane's pending question as `agents.list` gave it) or Continue, sent
  to any listed pane with `agents.send`, confirmed by the tap; other
  suggestions are ignored. `Input::SendMessage { pane_id, text, label }`:
  a message to a pane, confirmed by the tap.
- **Added:** `policy::build_message(date, title)`: Build's "approve and
  build the <date> plan, <title>", the title cleaned to what the daemon's
  filter takes.

## flankr-companion 0.8.10 — 2026-11-13 (the commit tagged `flankr-companion-v0.8.10`)

Strictly additive (a new function and constants; plan 20261112_03, the
2026-11-13 00:09 EST amendment, item 1). `build_message` is unchanged.

- **Added:** `policy::build_request(date, title)`: "approve and build the
  <date> plan, <title>, setting its status to In implementation first",
  at most `BUILD_MESSAGE_MAX` (256) characters, a long title cut at a
  word boundary and the status clause (`BUILD_STATUS_CLAUSE`) always
  kept.

## flankr-companion 0.8.11 — 2026-11-13 (the commit tagged `flankr-companion-v0.8.11`)

A fix, no API change (plan 20261112_03, the 2026-11-13 00:09 EST
amendment, item 1):

- **Fixed:** `policy::build_request` keeps a title's `. , ? :` only after
  a letter or digit and before a space, and an apostrophe only between
  letters, as the daemon's arbitrary-command filter takes them, so its
  message always passes unchanged ("v2.0" is "v2 0"; a `:` after a
  removed character goes).

## dev.flankr.plugins.policy 0.1.2 — 2026-11-13 (the commit tagged `dev.flankr.plugins.policy-v0.1.2`)

Plan 20261112_03, the 2026-11-13 00:09 EST amendment, item 2. Strictly
additive (an optional param and a result field): `build` without `once`
behaves as before.

- **Added:** `build { path, pane_id?, once: true }`: a plan that already
  has a task gets that task's row back unchanged, with nothing stored or
  notified. `build`'s row carries `existing` (`true` for that case,
  `false` for a new or re-armed task).

## flankr-companion 0.8.12 — 2026-11-13 (the commit tagged `flankr-companion-v0.8.12`)

Strictly additive (a variant on the `#[non_exhaustive]` `Input`; plan
20261112_03, the 2026-11-13 01:05 EST amendment):

- **Added:** `Input::ListAgents`: `agents.list` now, unless one is on its
  way or the client is offline (the Active tasks view's pull to refresh).

## flankr-companion 0.8.14 — 2026-11-13 (the commit tagged `flankr-companion-v0.8.14`)

No public API change (plan 20261022_03, the 2026-11-13 01:50 EST
amendment, living section L3; 0.8.13 is reserved for another plan):

- **Fixed:** the live question card answered from the view leaves the
  `AgentView` at once, also when the session gave no pending question to
  match it: on a tapped answer (`Input::Respond`, `Input::Suggested`), a
  message sent to the viewed agent, and `Input::RespondTo` for the viewed
  pane. It comes back if the send is refused, and a later question in the
  same words shows once the first is no longer live.

## dev.flankr.plugins.planning 0.1.3 — 2026-11-13 (the commit tagged `dev.flankr.plugins.planning-v0.1.3`)

Plan 20261113_02, step 1. Strictly additive (fields added on schema 1).

- **Added:** `plans.show`'s plan carries `questions`: the plan's open
  questions section (`heading`, `line`) and its numbered `items`, each
  with `n`, `line`, `lead`, `text`, `recommendation` and `answered` (the
  amendment's `index` and `timestamp`, or `null`); `null` with no
  section. The general agent's `planning_plan_show` tool gets it too.
- **Added:** each `plans.list` row carries `open_questions`, the count
  of items no amendment answered (`0` with no section).

## dev.flankr.plugins.policy 0.1.3 — 2026-11-13 (the commit tagged `dev.flankr.plugins.policy-v0.1.3`)

Plan 20261112_03, the 2026-11-13 01:52 EST amendment, items 2, 4 and 6.
Strictly additive (fields and rows added to `overview`'s answer).

- **Added:** each `overview` plan row carries `project` (`root`, and
  `name`, its folder's name) and `open_questions` (the count of the
  plan's open questions no amendment answered).
- **Added:** `overview` lists every Draft or In implementation plan of
  the projects it has read, with no pane and no task as well (its
  `agents` empty); an Implemented plan still shows only while it has a
  task.

## flankr-companion 0.8.15 — 2026-11-13 (the commit tagged `flankr-companion-v0.8.15`)

Plan 20261112_03, the 2026-11-13 01:52 EST amendment. Strictly additive
(fields appended to `PolicyPlanGroup`, and new types and a method).

- **Added:** `PolicyPlanGroup::project` (`PolicyProject { root, name }`)
  and `PolicyPlanGroup::open_questions`, from the policy plugin 0.1.3's
  `overview`.
- **Added:** `PolicyOverview::by_project(agents, order)` and
  `ProjectGroup` (`project`, `plans`, `key`, `idle_ms`): the Active tasks
  view's groups, one per project, a kept order first, then by most recent
  activity, **Not on a plan** last.

## dev.flankr.plugins.policy 0.1.4 — 2026-11-13 (the commit tagged `dev.flankr.plugins.policy-v0.1.4`)

Plan 20261112_03, the 2026-11-13 11:58 EST amendment. A patch, as the
owner keeps the current series; it changes which plan a pane is linked
to and which rows `overview` lists.

- **Added:** `linked_by` `goal`: the pane's Claude Code goal names the
  plan. It comes before the pane's armed task (`pinned`), for
  `overview` and for the policy's own matching.
- **Changed:** a link found on an `Implemented`, `Superseded`,
  `Retired` or `Consolidated` plan follows its `(by <plan>)`, else the
  newest plan whose `consolidates:` lists it; one that leads to no open
  plan is not made.
- **Changed:** `overview` lists no `Superseded`, `Retired` or
  `Consolidated` plan, even with a task; an `Implemented` plan shows
  only while it has a task, with no agents. A pane linked to a plan
  that has since closed is in `unlinked`.
- **Changed:** `current_step` also takes the step the agent's reply
  names ("starting step N", "step N done" and the like), kept at the
  highest seen.

## libflankr_proto 0.5.16 — 2026-11-14 (the commit tagged `libflankr_proto-v0.5.16`)

Plan 20261114_01 (active tasks overview), step 2. Strictly additive
(fields appended, by the owner's ruling that appending is additive). A
literal that names every field has to name the new ones.

- **Added:** `common::AgentInfo::working: bool` (still producing: the
  pane's timer advanced, or with no timer an open tool call or a write
  within 60 s; off the wire when `false`), `last_activity:
  Option<String>` (RFC 3339 on the daemon's clock, when the timer last
  advanced or the transcript was written) and `goal: Option<String>`
  (the agent's own goal, as Claude Code's session sets it), each absent
  from an older daemon.
- **Added:** `common::ChildInfo::working: bool` and `last_activity:
  Option<String>`, the same for a subagent.

## flankr-companion 0.8.16 — 2026-11-14 (the commit tagged `flankr-companion-v0.8.16`)

Plan 20261114_01 (active tasks overview), step 2. Strictly additive (a
method and two functions). It takes libflankr_proto 0.5.16, additive, and
passes `AgentInfo`'s and `ChildInfo`'s new `working`, `last_activity`
and `goal` through as they come.

- **Added:** `policy::ProjectGroup::main_agent(agents)`: of the
  project's plans' agents and every agent whose directory lies in its
  root, no shells, the one with the newest `last_activity` (the least
  `idle_ms` from an older daemon); `None` for **Not on a plan** or a
  project with no agent.
- **Added:** `policy::last_activity_secs(&AgentInfo)` and
  `policy::in_project(&AgentInfo, root)`.

## flankr-audio 0.4.0 — 2026-11-16 (the commit tagged `flankr-audio-v0.4.0`)

The camera QR repair is available through libmorph 0.9.0, which takes
libmobile 0.5.0. **Breaking** under Critical Rule 5.5: the public `morph`
feature depends on a new incompatible libmorph minor version.

## flankr-audio 0.4.1 — 2026-11-16 (the commit tagged `flankr-audio-v0.4.1`)

- libmorph 0.9.1 → 0.9.2 and libmobile 0.5.1 → 0.5.2; the public audio
  API is unchanged.

## libflankr_proto 0.5.17 — 2026-11-19 (the commit tagged `libflankr_proto-v0.5.17`)

Plan 20261119_02 (the libhardline extraction), step 7. No breaking
change: every public path, constant, type, field and signature is as in
0.5.16, and the wire is unchanged. `link` and `envelope` are now wrappers
over libhardline (pinned by git rev), fixed to flankr's profile.

- **Added:** `link::FLANKR_PROFILE`, libhardline's `Profile` for the
  scheme `flankr` (prefixes `flankr1` and `flankrkey1`, prologue
  `flankr.link/1`), which every wrapper uses.
- **Added:** `link::LinkError` (now libhardline's, re-exported, as is
  `link::NoiseError`) has the variants `Protocol`, `NotReady`, `Vault` and
  `CannotPair` after the old ones; it is `#[non_exhaustive]`, as before.
- **Added:** `From` conversions between `link::PairingPayload`,
  `link::DeviceCode`, `link::PairingStringError` and libhardline's types,
  and from libhardline's tokio `Accepted` to `link::Accepted`.
- **Changed (not breaking):** `LinkStream::recv`, `recv_message` and the
  `LinkReader` methods are cancel-safe. On a pairing session the result is
  sent once and the session is then closed; `into_split` of a pairing
  session gives closed halves. `recv_message` refuses a message of another
  kind once it is whole rather than at its first frame (a message of
  another kind over 1 MiB is now `MessageTooLarge`, not `BadFrame`).
- The envelope's `V2`, `Id`, `Request`, `Notification`, `Response`,
  `ErrorObject` and `Incoming` are libhardline-jsonrpc's, re-exported; they
  serialise as before. Builds without `link` now depend on libhardline's
  core as well. The crate no longer depends on snow, bs58, blake2 or bip39
  directly.

## libflankr_proto 0.5.18 — 2026-12-05 (the commit tagged `libflankr_proto-v0.5.18`)

- **Added** the feature `link-core`: the link's parts that do no I/O
  (`FLANKR_PROFILE`, `Kind`, `Message`, keys, the pairing string and
  device code, the pairing words and the pairing messages), with no
  tokio. `link` now turns it on and adds the tokio streams and
  handshakes as before; every path under `link` is unchanged.

## libflankr 0.1.0 — 2026-12-05 (the commit tagged `libflankr-v0.1.0`)

The first version of `libflankr`, the client side of flankr apart from
voice and the phone's screens, moved out of flankr-companion
(docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md). Another project
uses it as a git dependency. Its public API:

- **Added:** the re-exported crates `libflankr_proto` (with its feature
  `link-core`, no tokio), `libflankr_term`, `libflankr_blob` and
  `libhardline` (rev cf596d5).
- **Added:** `net`, the connections to every remote, sans-IO: `Net<S>`
  (`new`, `start`, `handle`, `link_bytes`, `terminals`), `NetIn`,
  `NetOut`, `RemoteKey`, `Dial`, `NetConfig`, the `Session` trait,
  `Route`, `NetInput`, `NetEvent` and `DeviceCodeFallback`; `Backoff`
  (libhardline's); the constants `TICK`, `MAX_LINE`, `CONNECT_TIMEOUT`,
  `HANDSHAKE_TIMEOUT`, `PAIRING_RETRY`, `PAIRING_WINDOW`,
  `REVOKE_TIMEOUT`, `CHECK_TIMEOUT` and `RESULT_GRACE`.
- **Added:** `drive`, `Net` run over a runtime: `drive()` and the traits
  `Runtime`, `Stream`, `ReadHalf` and `WriteHalf` (native `async fn`),
  re-exported at the root.
- **Added:** `runtime`: `Tokio` with `TokioStream`, `TokioRead` and
  `TokioWrite` (feature `tokio`), and `AsyncIo` with `AsyncIoStream`
  (feature `async-io`).
- **Added:** `client` (feature `thread`, which turns on `tokio`):
  `Client<S>` (`spawn`, `spawn_tapped`, `send`, `poll`, `wait_timeout`,
  `link_bytes`, `terminals`), `ClientConfig` (`NetConfig`, with
  `NetConfig::new`), `default_device_name`, `device_name_from` and
  `default_socket_path`; `Client` and `ClientConfig` at the root.
- **Added:** `core`: `Core<T>`, the connection's state every client
  needs (`hello`, request ids and replies, pings, capabilities, plugin
  calls, terminals and transfers), `CoreEvent`, `Routed`,
  `TerminalEvent`, `Capabilities`, and `PING_IDLE`,
  `PING_IDLE_BACKGROUND`, `PING_WAIT` and `PING_WAIT_RESUME`.
- **Added:** `output::Output<E>`, at the root: what a session asks its
  driver to do.
- **Added:** `blob`: `Blobs`, `BlobOutput`, `Attachment`, `PreviewCache`,
  `token`, `PREVIEW_CACHE_FOLDER` and `PREVIEW_CACHE_MAX`.
- **Added:** `keys`: `KeyStore`, `FileKeyStore`, `Remotes`, `RemoteInfo`,
  `encode_remotes`, `decode_remotes` and `migrated`, with libhardline's
  `RemoteId`, `ServerRecord`, `base_hostname`, `decode_legacy_server`,
  `fingerprint_hex`, `nickname`, `LEGACY_KEY_NAME`, `MAX_REMOTES` and
  `NICKNAME_MAX`.
- **Added:** `remote_state`: `RemoteStore`, `LastSession`, `StateMeta`,
  `STATE_FILE`, `SESSIONS_FILE` and `STATE_SCHEMA`.
- **Added:** `scan`: `read`, `read_data_url`, `read_qr`, `Pairing`,
  `DATA_URL_PREFIX` and libhardline's `is_loopback`.
- **Added:** `terminal`: `Terminals`, `TerminalStatus` and `key_batches`.
- No feature is on by default; with none, the crate does no I/O and
  needs no async runtime.

## qrcodeurl 0.1.1 — 2026-12-05 (the commit tagged `qrcodeurl-v0.1.1`)

The first separately numbered version of the workspace crate `qrcodeurl`,
a path dependency of flankr, flankr-companion and libflankr, not
published. Its tags carry the crate's name.

- **Added:** `Qr::terminal_black_on_white`, the terminal rendering in
  colours of its own: every line, quiet zone included, sets a black
  foreground on a bright white background (SGR `30;107`) and ends with a
  reset (SGR `0`), so the code is dark on light whatever the terminal's
  theme. `Qr::terminal` and `Terminal` are unchanged.

## qrcodeurl 0.1.2 — 2026-12-05 (the commit tagged `qrcodeurl-v0.1.2`)

- **Changed (a fix):** `Qr::terminal_black_on_white` fills every cell with
  its two modules' colours: the background is the bottom module (SGR 40
  or 107) and an upper half block `▀` in the foreground (SGR 30 or 97) the
  top one, or a space where they match. The line spacing a terminal adds
  below a glyph takes the background, so it no longer draws a light line
  through every row of the code. Lines still start with SGR `30;107` and
  end with SGR `0`; the glyphs within them are no longer those of
  `Qr::terminal`.

## flankr-companion 0.8.17 — 2026-12-05 (the commit tagged `flankr-companion-v0.8.17`)

Plan 20261205_01 (the libflankr extraction), step 10. A patch under the
0.8.x hold: every public path, field, variant and signature is as in
0.8.16; the client layer that is not about voice now lives in libflankr
0.1.0, a new dependency, and is re-exported here at its old paths.

- **Changed (not breaking):** `keys`, `scan`, `terminal`'s `Terminals`,
  `TerminalStatus` and `key_batches`, `remote_state`'s `LastSession`,
  `StateMeta` and file constants, `blob`'s items, `Backoff`, the pairing
  and check timeouts (`PAIRING_RETRY`, `PAIRING_WINDOW`,
  `REVOKE_TIMEOUT`, `CHECK_TIMEOUT`, `RESULT_GRACE`), the ping constants,
  `DeviceCodeFallback`, `default_device_name`, `device_name_from` and
  `default_socket_path` are libflankr's (or libhardline's), re-exported
  with the same names, fields and values.
- **Changed:** `client::Output` is now a type alias of
  `libflankr::Output<Event>`, with the same variants, fields and derives;
  building, matching and `Output::Variant` paths work as before, but its
  variants can no longer be imported with `use` through the alias. The
  owner accepted this as a patch under the hold.
- **Added:** `impl From<libflankr::net::NetEvent> for Event`, each to the
  variant of the same name.
- **Added:** `impl libflankr::net::Session for client::State`.
- `Companion` runs on libflankr's `Client<State>`, on its `net` thread as
  before; the direct dependencies on libhardline and tokio are gone.

## qrcodeurl 0.1.3 — 2026-12-06 (the commit tagged `qrcodeurl-v0.1.3`)

- **Added:** `Qr::terminal_bordered`, the cells of
  `Qr::terminal_black_on_white` inside a calibration border that a
  camera-side reader measures the terminal's grid by: a 2-module quiet
  zone in place of the 4-module one; a ruler column down each side whose
  text rows alternate `█` and `▀` in black on bright white, `█` first; a
  tick row above and below alternating black and white cells from black
  at the first column inside the rulers; and an empty line above and
  below. Its text, with a newline after it, is byte for byte what
  libtextcode's `examples/terminal.rs --border` prints, the reference
  drawing of libtextcode's plan 20261205_01 (its 2026-12-06 16:05 EST
  amendment).
  `Qr::terminal_black_on_white` is unchanged.

## flankr-companion 0.8.18 — 2026-12-06 (the commit tagged `flankr-companion-v0.8.18`)

The active tasks cards and project history plan, step 1. Additive, a
patch under the 0.8.x hold:

- Added: `PolicyPlanGroup::updated_at`, optional (`#[serde(default)]`):
  RFC 3339, the plan's newest change. An older daemon sends none.
- Added: `PolicyPlanGroup::updated_secs` and `status_base`, and the
  free function `status_base`.
- Added: `PLANS_PER_PROJECT`, `PLAN_FRESH_SECS`, `HISTORY_EXCLUDED`.
- Added: plan selection, `PlanPlacement`, `place_plans` and
  `shown_plans`; policy display, `PolicyShown` and `policy_shown`.
- Added: card and project classes, `CardActivity`, `project_active`,
  `CardPlace`, `card_place`, `has_allocated_session`, `ProjectOrder` and
  `order_projects`.

## flankr-companion 0.8.19 — 2026-12-06 (the commit tagged `flankr-companion-v0.8.19`)

The active tasks cards and project history plan, step 3, as its
2026-12-06 20:50 EST amendment reads decision 2.3. A patch under the
0.8.x hold; no signature changes, but `place_plans` answers
differently:

- Changed: `place_plans` and `shown_plans` show every plan that is In
  implementation or has a task, however many or old, and fill the places
  left of `PLANS_PER_PROJECT` with the newest others. A plan with no
  `updated_at` is never `Stale`; it still sorts as the oldest.

## flankr-companion 0.8.20 — 2026-12-06 (the commit tagged `flankr-companion-v0.8.20`)

The active specs and subagents plan, step 3. Additive, a patch under the
0.8.x hold:

- Added: `PolicyPlanGroup::questions` (`#[serde(default)]`, left out when
  empty) and `PlanQuestion`.
- Added: `SPEC_RECENT_SECS` and `spec_in_progress`.
- Added: `SUBAGENT_RECENT_SECS`, `SubagentRow`, `SubagentRows` and
  `subagent_rows`.
- Added: `spec_prompt_recipient`.
- Added: `SpecPrompt` and `SpecPrompt::of`, read from the planning
  plugin's `prompts.list`.

## flankr-audio 0.5.0 — 2026-12-06 (the commit tagged `flankr-audio-v0.5.0`)

- **Breaking** under Critical Rule 5.5: the public `morph` feature moves
  from libmorph 0.9.2 to 0.13.0 (and libmobile 0.5.2 to 0.5.8), a new
  incompatible libmorph minor version. Its own audio API is unchanged.

## flankr-audio 0.5.1 — 2026-12-06 (the commit tagged `flankr-audio-v0.5.1`)

- libmorph 0.13.0 → 0.13.1 (compatible) for the `morph` feature, with the
  companion app; the public audio API is unchanged.

## flankr-audio 0.5.2 — 2026-12-06 (the commit tagged `flankr-audio-v0.5.2`)

- libmorph 0.13.1 → 0.13.2 (compatible) for the `morph` feature, with the
  companion app; the public audio API is unchanged.

## libherdr 0.3.3 — 2026-12-07 (the commit tagged `libherdr-v0.3.3`)

Strictly additive (a field appended to a struct):

- **Added:** `PaneInfo::foreground_cwd: Option<String>`, the working
  directory of the pane's foreground process as herdr reports it. It
  differs from `cwd` when the agent has moved, as into a worktree after
  starting in the repository. Before, it was left in `extra`.

## flankr-audio 0.6.0 — 2026-12-07 (the commit tagged `flankr-audio-v0.6.0`)

Voice setting and shared models, step 1
(`docs/design/20261207_02_VOICE_SETTING_AND_SHARED_MODELS_PLAN.md`).

- **Breaking** under Critical Rule 5.5: libvoicexn, re-exported as
  `flankr_audio::libvoicexn`, moves from 0.2.0 to 0.4.2, with
  `models-verify`. Its own breaking changes: `SttRequest` is no longer
  `Copy`, `SttEvent` gains `Vocabulary`, and the `morph` module is gone.
- Added: `AudioConfig::in_roots(&ModelRoots, Option<PathBuf>) ->
  Result<AudioConfig, NotFound>`, the models from the first complete copy
  of each in the roots.

## flankr-audio 0.6.1 — 2026-12-07 (the commit tagged `flankr-audio-v0.6.1`)

Voice setting and shared models, step 3
(`docs/design/20261207_02_VOICE_SETTING_AND_SHARED_MODELS_PLAN.md`).

- Added: `Ding`, the built-in chime on a speaker with no voice session:
  `Ding::spawn(Format) -> (Ding, Playback)`, `Ding::open_default()` with
  `cpal`, `Ding::spawn_morph(Format) -> (Ding, libmorph::Source)` with
  `morph`, and `Ding::ding()`. No model loads and no microphone is
  opened.

## flankr-audio 0.6.2 — 2026-12-08 (the commit tagged `flankr-audio-v0.6.2`)

- libmorph 0.13.2 → 0.13.3 (compatible) for the `morph` feature, with the
  companion app; the public audio API is unchanged.

## libflankr_proto 0.5.19 — 2026-12-08 (the commit tagged `libflankr_proto-v0.5.19`)

The tasks CLI and message times plan, step 1
(`docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md`). Additive,
a patch:

- **Added** the module `tasks`: the Active tasks score shared by the app
  and the daemon. `PRIORITY_BOOST_SECS` (a day) and `PLAN_FRESH_SECS`
  (three days); `SignalKind` (`Working`, `LastActivity`, `PlanUpdated`,
  `Asked`, `Task`; non-exhaustive) and `Signal`, with `Signal::score`;
  `score(&[Signal]) -> Option<(f64, usize)>`, the newest signal after the
  boost and which one gave it; `active(score, now)`, within three days.
  And `tasks.list`'s wire types: `TasksListParams` (`all`), `TasksList`,
  `TaskRow` and `SignalRow`.
- **Added** `AgentInfo::activity_source`, optional and appended: where
  `last_activity` came from, `"timer"`, `"message"` or `"file"`. Absent
  from an older daemon.

## flankr-companion 0.8.21 — 2026-12-08 (the commit tagged `flankr-companion-v0.8.21`)

The tasks CLI and message times plan, step 4
(`docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md`). No API
change, a patch under the 0.8.x hold:

- Changed: `policy::PLAN_FRESH_SECS` is now a re-export of
  `libflankr_proto::tasks::PLAN_FRESH_SECS`, the same value at the same
  path.
