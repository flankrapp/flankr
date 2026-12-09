---
title: The top bar's status, a connection dot beside the gear and a voice line only while it loads
date: 2026-12-07
status: In implementation
covers: "The overview's two status lines under the title go. The connection becomes a small coloured dot in the title bar, at the left of the settings gear: green when connected, amber while connecting or retrying, red when not paired or the link has failed; a tap on it shows what the line used to say. The voice line shows only while the voice models load (\"loading voices…\"), then \"voice ready\" for three seconds, then nothing; a model that fails to load stays as a warning line."
sources:
  - "The owner, 2026-12-07: \"write a new plan for the status lines in the top bar, it should only show loading voices... while they are actually loading, then voice ready for a short time after words. the connection status should be moved to an icon to the left of the settings gear, showing the status by color (green, amber, red) as a small dot\"."
  - "The companion at 537202f: `apps/companion/src/overview.rs` (`settle`: the title, then `self.status`, the link and sound lines at `STATUS_PT` 15 pt, then the note, then the divider), `src/lib.rs` (`self.link` set on `Event::Connected`, `Event::Disconnected` and pairing; `self.sound` set to \"loading the voice…\", \"ready\", the gate's states, \"STT model missing: …\", \"TTS model missing: …\", and \"microphone off\" without the microphone; both passed to `Overview::set_status` and the pairing screen's `View.status`), `src/titlebar.rs` (the registered icons, left to right, the gear last before the ⋮, at most `MAX_ICONS`), `src/overview/gear.rs` (44 pt target), `src/theme.rs` (`Role::Green`, `Role::Yellow`, `Role::Red`)."
related:
  - "docs/design/20261023_04_OVERVIEW_PLAN.md (the overview's title and status lines)"
  - "docs/design/20261028_04_PLUGINS_PLAN.md (the title-bar icons, decision 3.6)"
  - "docs/design/20261207_02_VOICE_SETTING_AND_SHARED_MODELS_PLAN.md (when the voice models load: only with *Voice* on)"
depends_on: []
living_sections: []
---

# The top bar's status

## 1. What it is

Under the overview's title are two lines of dim text that are always
there: the link ("connected to mini", "disconnected · retrying in 4 s")
and the voice ("loading the voice…", "ready", "listening…", "microphone
off"). They take two lines of the screen to say what is mostly
unchanging.

This plan moves the connection into a small coloured dot in the title
bar, beside the settings gear, and shows the voice line only while the
models load and for a moment after.

### Not in this plan

- The pairing screen. Its status lines explain pairing ("not paired ·
  paste a pairing URL below") and stay as they are.
- The note line under the status (pairing failures, build errors, and
  the like). It stays, and takes the status lines' place when it shows.
- What the link does. Only how its state is shown changes.

## 2. Decisions

### 2.1 The connection dot

1. **Where.** In the title bar, immediately at the left of the settings
   gear, on the screens with the gear (the overview and the agent view).
   When the gear has moved into the ⋮ menu (more than `MAX_ICONS`
   icons), the dot stands immediately at the left of the ⋮. It isn't one
   of the registered icons: it doesn't count towards `MAX_ICONS` and is
   never moved into the menu.
2. **How it looks.** A filled circle 8 pt across, centred in a 28 pt
   square touch target, on the title line's centre. No ring, no label.
3. **Its colour**, from the theme's roles, for the remote in use:

   | State | Colour | When |
   | --- | --- | --- |
   | Connected | green (`Role::Green`) | after `Event::Connected`, until `Disconnected` |
   | Connecting | amber (`Role::Yellow`) | paired, from start until the first `Connected`; after a `Disconnected` with a retry scheduled (`retry_in_ms > 0`); while pairing |
   | Failed | red (`Role::Red`) | not paired; a `Disconnected` with no retry; a pairing that failed |

4. **A tap on it** shows the text the link line shows today ("connected
   to mini", "disconnected · retrying in 4 s", "not paired"), in the
   app's tooltip style under the dot, for 3 seconds or until the next tap
   anywhere. The colour isn't the only way to read the state.
5. While amber, the dot doesn't blink or pulse: the frame rate stays
   where it is.

### 2.2 The voice line

1. **While the models load** it reads "loading voices…": from when the
   audio session starts until both `TtsLoaded` and `SttLoaded` have come
   (or one of them has failed).
2. **Then** it reads "voice ready" for 3 seconds after the second of
   them, and then is gone.
3. **A model that fails to load** gives a line in the theme's warning
   colour, "voice models missing" (the full error is in the log), which
   stays until the session starts again (turning *Voice* off and on, or a
   restart).
4. **Nothing else** is shown there: the gate's states ("listening…",
   "hearing", "finishing") and "microphone off" are no longer status
   text. The record button already shows listening, and *Microphone* is
   in Settings.
5. **With *Voice* off** (plan 20261207_02) no session starts and the line
   never shows.

### 2.3 The layout

With no voice line and no note, nothing is drawn between the title and
the divider, and the cards move up by the two lines' height (about 41 pt
at 15 pt text). When the voice line or the note shows, it takes one line
under the title, and the cards move down by that line while it is there.
The move is immediate, as the note's is today.

## 3. Versions

The companion app: the next 0.8.x patch (held at 0.8.x), with its
`apps/UPDATES.md` entry:

- Changed: the connection status is a small coloured dot beside the
  settings gear: green when connected, amber while connecting, red when
  not connected. Tap it to read the details.
- Changed: the voice status shows only while the voices load, and "voice
  ready" for a moment after.

No crate changes.

## 4. Steps

1. **The dot.**
   - A `ConnectionDot` (state, rect, `place`, `draw`, `contains`) in
     `apps/companion/src/titlebar.rs`, placed by the title bar's layout
     at the left of the gear or the ⋮; the state from `Event::Connected`,
     `Event::Disconnected` and pairing, kept beside `self.link`; the tap's
     tooltip.
   - The link line removed from `Overview::set_status`.
   - Tests: the colour for each event in 2.1.3; its place with the gear,
     and with the gear in the ⋮; a tap shows the link text.

   **Done when:** the companion's checks pass, and on the S23 a screenshot
   in `out/companion/<YYYYMMDD_NN_connection_dot>/` shows the green dot
   at the left of the gear with no link line, and one after stopping the
   daemon shows it amber.

2. **The voice line.**
   - `self.sound` replaced by a voice status (`Loading`, `Ready { until }`,
     `Failed`, `None`) as 2.2 says; the overview given one optional line;
     the layout of 2.3; the app's version and `apps/UPDATES.md` entry (3).
   - Tests: loading until both models load; "voice ready" gone after 3
     seconds; a failure stays; nothing with *Voice* off; the cards'
     top with and without a line.

   **Done when:** the checks pass, and on the S23 screenshots in the same
   folder show "loading voices…" at start, "voice ready" after the
   models load, and no line a few seconds later.

## 5. Open questions

1. **The gate's states.** Recommended: no longer shown as text (2.2.4),
   since the record button shows listening. The other way keeps
   "listening…" and "hearing" in the voice line while they last.
2. **The dot on the agent view.** Recommended: yes, beside its gear, as
   on the overview, so the connection can be seen from either screen.

## Amendment — 2026-12-07 23:12 EST: approved with the recommended answers

The owner approved this plan on 2026-12-07 ("yes", to "Approve the top
bar status plan with the recommended answers?"). Section 5's open
questions are settled as recommended, which the body already says, so
nothing in it changes: the gate's states are no longer shown as text,
and the dot shows on the agent view beside its gear as on the overview.
The status stays `Draft` until the commit that implements step 1 sets
`In implementation`.

## Amendment — 2026-12-09 13:41 EST: implementation started

Implementation has started with step 1, and this document is now
immutable (Critical Rule 1.5). It changes only on the owner's explicit
instruction.
