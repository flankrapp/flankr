---
title: A global Voice setting, and the voice models in the shared voicexn folder
date: 2026-12-07
status: Implemented
covers: "The companion's Settings gain a global *Voice* toggle; *Microphone*, *Speak coding responses*, *Speak agent (Gemini) responses* and the voice picker (renamed *Speaking voice*) depend on it, and with it off no voice models load. On Android, when the app starts or Settings is left with *Voice* on and All files access off, a dialog titled *Enable voice models* explains that the models are kept in the voicexn folder on shared storage and opens Android's All files access page. flankr-audio moves to libvoicexn 0.4.2, finds the models in the shared root before the app's own folder, and moves the app's own copies there with `models::migrate`. The app writes nothing on shared storage outside the voicexn folder."
sources:
  - "The owner, 2026-12-07, in order: \"for apps with voice active it should confirm that the user wants to enable access to shared models\"; \"just that it should only show that dialog if voice is enabled in the app, such as in flankr in the settings screen\"; \"we should make Voice a global setting, the others depend on it. we exiting settings or starting the app with voice enabled it shows that dialog with the Enable voice models and a note about voice models being stored in a shared location\"; \"also state that app doesn't make changes to other directories, and it can just say in the voicexn directory on shared storage\"; \"yes, write them\"."
  - "libvoicexn docs/design/20261207_01_SHARED_MODELS_FOLDER_PLAN.md (In implementation): `models::ModelRoots`, `android_shared_root`, `SttConfig::in_roots`, `TtsConfig::in_roots` (0.4.1) and `models::migrate` (0.4.2, its step 6), pushed to github.com/tmzt/libvoicexn at 07ffd14."
  - "libmorph 0.13.2 (57ac461, the companion's revision): `mobile-all-files-access`, `ctx.all_files_access()`, `ctx.open_all_files_access_settings()`, `ctx.external_storage_dir()`; libmorph-build's `gradle_project(id).all_files_access()`."
  - "The companion at ead26ad: `apps/companion/src/settings.rs` (`Settings`: `microphone`, `speak_coding`, `speak_gemini`, `voice`), `src/settings/screen.rs` (the Sound and Voice sections), `src/settings/confirm.rs` (the confirming modal), `src/lib.rs` `audio_config` (the models in `<data dir>` on Android, `--models` on the desktop), `build.rs`; `crates/flankr-audio` 0.5.2 on libvoicexn v0.2.0 (32b8032), re-exporting it (`pub use libvoicexn`)."
related:
  - "docs/design/20261024_02_SETTINGS_SCREEN_PLAN.md (the Settings screen this changes)"
  - "docs/design/20261022_04_COMPANION_APP_PLAN.md (flankr-audio)"
  - "libvoicexn docs/design/20261207_01_SHARED_MODELS_FOLDER_PLAN.md (amended alongside: an app asks for this access through its own voice setting)"
depends_on:
  - "libvoicexn 0.4.2 (pushed)"
living_sections: []
---

# A global Voice setting, and the voice models in the shared voicexn folder

## 1. What it is

The companion keeps its voice models (Phonon and Kyutai STT, 1.1 GB on
Android) in its own data folder. Other apps on the same phone use the same
models through libvoicexn, and each keeps its own copy. libvoicexn 0.4.2
can share one copy in a folder on shared storage, `voicexn/models`, which
an app reads with Android's All files access.

The companion asks for that access only when it uses voice. To say when
that is, voice becomes one setting, *Voice*, which the voice options
depend on. When *Voice* is on and access is off, the app shows a dialog,
*Enable voice models*, that explains where the models are kept and opens
Android's page for the switch.

### Not in this plan

- Asking by voice. The dialog is on screen only.
- The desktop's shared root. On the Mac the companion keeps `--models`
  (default `models/`) and looks in libvoicexn's desktop root after it, as
  2.4 says; there is no permission and no dialog there.
- Downloading models. A model that is in neither folder is still reported
  missing, as today.

## 2. Decisions

### 2.1 The *Voice* setting

1. `Settings.voice_enabled: bool`, saved in `settings.toml` as
   `voice_enabled`. Its row, *Voice*, a toggle, is the first row of the
   **Voice** section of the Settings screen.
2. The rows that depend on it:
   - *Microphone* (Voice section);
   - *Speak coding responses* and *Speak agent (Gemini) responses*;
   - the voice picker, renamed from *Voice* to *Speaking voice* so the two
     rows don't share a name (Sound section, "‹ Default ›").

   While *Voice* is off they are drawn inactive, as `option_row`'s
   inactive rows are, keep their saved values, and take no taps. Turning
   *Voice* on again gives them back as they were. *All sound* and *Ding
   when an agent is done* don't depend on it: the ding is a built-in chime
   and needs no model.
3. While *Voice* is off:
   - no `AudioSession` runs: no model loads, the microphone isn't opened,
     and nothing is spoken; the ding still plays through the app's own
     output, as it does with no models;
   - the client is told as if *Microphone* and both speak options were off
     (`Settings::to_client`), so the daemon sends nothing to be spoken.
   Turning *Voice* on starts the session; turning it off stops it and
   releases the microphone.
4. The default:
   - a `settings.toml` with no `voice_enabled` key (an install from before
     this plan): on if any of *Microphone*, *Speak coding responses* or
     *Speak agent (Gemini) responses* is on, so nobody loses what they had;
   - no `settings.toml` (a new install): off.
5. *Voice* has an ⓘ, opening this text in an `InfoModal`: "Voice turns on
   speech: the microphone, and responses read aloud. It uses voice models
   on this device."

### 2.2 The dialog

1. **When.** On Android, with *Voice* on and All files access `Missing`:
   - when the app starts, once the first screen is up;
   - when Settings is closed ("‹" or Back), including right after *Voice*
     was turned on.

   It isn't shown on the desktop (`NotRequired`), and never while *Voice*
   is off. It is shown again at each of those moments while both still
   hold; *Not now* doesn't silence it for later.
2. **What it says.** A libcontrols `ModalDialog`, centred over a dimmed
   screen, as the confirming modal (`settings/confirm.rs`) is, with its
   text in `copy/SETTINGS_COPY.md`:
   - Title: **Enable voice models**
   - Text: "Voice models are stored in the voicexn folder on this
     device's shared storage, so other apps that use them can share one
     copy. Android asks you to allow access to all files for this, but the
     app doesn't change anything outside the voicexn folder."
   - Buttons: *Not now*, and *Enable voice models* (the action, in the
     accent colour, not red). A tap outside it or Back is *Not now*.
3. **Enable voice models** calls `ctx.open_all_files_access_settings()`,
   which opens Android's All files access page for the companion. The
   dialog closes. An error is logged and shown as a notice in the dialog,
   "Couldn't open Android's settings".
4. **Coming back.** On resume, the app reads `ctx.all_files_access()`.
   - `Granted`: the models are looked for again (2.3) and the session
     restarts on what was found; the app's own copies are moved (2.4).
   - Still `Missing`: nothing is shown until the next moment in item 1.
5. **Not now** closes the dialog. Voice stays on, with whatever the app's
   own folder holds: the models load from there as today, or are reported
   missing.

### 2.3 Finding the models

flankr-audio moves from libvoicexn v0.2.0 to 0.4.2, with
`models-verify`. `AudioConfig` gains

```rust
/// The models from the first complete copy in `roots`, with the
/// platform's defaults and the `VOICEXN_*` overrides, as `new` gives;
/// `vocab_file` as given.
pub fn in_roots(roots: &ModelRoots, vocab_file: Option<PathBuf>)
    -> Result<Self, NotFound>;
```

and `audio_config` in `src/lib.rs` builds the roots:

1. `VOICEXN_MODELS` (`ModelRoots::from_env`);
2. on the desktop, `--models <dir>` as `Explicit`;
3. the shared root: on Android `android_shared_root(external_storage_dir)`
   while access is `Granted`; on the desktop `desktop_shared_root()`;
4. the app's own folder, `App`: the data folder on Android, `models/` on
   the desktop when `--models` isn't given.

A model in no root is reported as today, with `NotFound`'s list of the
roots tried in the log. `vocab.txt` stays the companion's own, in its data
folder, written by `Vocabulary` and read when STT loads, wherever the
model is.

### 2.4 Moving the app's own copies

On Android, once access is `Granted` (at start, or on coming back from the
settings page), a thread named `migrate` calls `models::migrate` for each
model found in the app's own folder (the `App` root alone): Phonon with
all its files, and STT with the files of the quantization it loads. As
libvoicexn 2.9 says, it copies them into the shared root, checks each
SHA-256, then deletes only the files it moved from the app's folder. The
session keeps running on the copies it opened; the next start loads them
from the shared root. A failure is logged, and the app's copy is kept.

*Delete data* already keeps the model folders in the data folder (the
`keep` list); it never touches shared storage.

### 2.5 Nothing outside the voicexn folder

The companion writes on shared storage only under
`<external storage>/voicexn/`: libvoicexn's `install` writes the model
folder and its staging under `voicexn/models/.voicexn/partial/`. It
creates, moves or deletes nothing else there, and deletes only its own
files in its private data folder. All files access lets it read and
write every folder; the app's code uses it for that one folder.

A test (step 2) holds it to this: a migration into a temporary "external
storage" folder with other folders and files in it leaves every path
outside `voicexn/` exactly as it was (names, sizes and modification
times).

### 2.6 The manifest

`build.rs` adds `.all_files_access()` (libmorph-build at the companion's
revision, 3a79080, has it), and the Android `libmorph` dependency gains
the `mobile-all-files-access` feature.

## 3. Versions

- **flankr-audio 0.5.2 → 0.6.0.** It re-exports libvoicexn, which moves
  from 0.2.0 to 0.4.2, not semver-compatible, so by Critical Rule 5.5 the
  release bumps the minor version even where its own API is additive
  (`AudioConfig::in_roots`). flankr-audio is not in the Held versions
  table. The `VERSIONS.md` entry names libvoicexn 0.2.0 → 0.4.2 and is
  marked **Breaking**; the tag is `flankr-audio-v0.6.0`.
- **The companion app**: the next 0.8.x patch (held at 0.8.x), with its
  `apps/UPDATES.md` entry:
  - Added: a *Voice* setting that turns speech on and off, with the
    microphone and the read-aloud options under it.
  - Added: when voice is on, the app offers to keep the voice models in
    the voicexn folder on shared storage, so other apps can share them.
  - Changed: the voice picker is now *Speaking voice*.
- **flankr-companion**: unchanged unless `to_client` needs a change there;
  if it does, a patch (held at 0.8.x).
- The daemon: unchanged.

## 4. Steps

1. **flankr-audio on libvoicexn 0.4.2.**
   - The dependency at libvoicexn 07ffd14 (`v0.4.2`) with
     `models-verify`; `AudioConfig::in_roots`; whatever 0.3 and 0.4
     changed in the calls flankr-audio makes.
   - Tests: `in_roots` takes the first complete root, and keeps the
     `vocab_file` it is given.
   - The `VERSIONS.md` entry and the tag `flankr-audio-v0.6.0`.

   **Done when:** `cargo fmt -p flankr-audio -- --check`, `cargo clippy
   -p flankr-audio --all-targets` and `cargo test -p flankr-audio` pass,
   and the tag is made.

2. **The companion finds and moves the models.**
   - `audio_config` builds the roots of 2.3; the migration of 2.4; the
     manifest of 2.6.
   - The test of 2.5, and a test that with access `Missing` the shared
     root isn't among the roots.

   **Done when:** the companion's checks pass, and on the S23, with
   access granted by `appops` and Phonon only in the app's data folder,
   the app moves it to `/storage/emulated/0/voicexn/models` and the next
   start loads both models from there (logged as `Shared`).

3. **The *Voice* setting.**
   - `voice_enabled` and its default (2.1.4); the row, its ⓘ, the
     dependent rows inactive; *Speaking voice*; the session started and
     stopped with it; `to_client` as 2.1.3 says.
   - Tests: the default from an old file and with no file; the dependent
     rows inactive and their values kept; `to_client` with *Voice* off.

   **Done when:** the checks pass, and on the S23, turning *Voice* off
   releases the microphone (Android's microphone indicator goes out) and
   turning it on again loads the models and listens.

4. **The dialog.**
   - 2.2, with its copy in `copy/SETTINGS_COPY.md`; the app's version and
     `apps/UPDATES.md` entry (3).
   - Tests: shown at start and on leaving Settings only with *Voice* on
     and access `Missing`; *Not now* closes it; never on the desktop.

   **Done when:** on the Tab S9+, with access off, the dialog shows at
   start; *Enable voice models* opens the All files access page; after
   turning the switch on and coming back, the models load from the shared
   folder; and with *Voice* off, it doesn't show.

## 5. Open questions

1. **Where *Voice* goes.** Recommended: the first row of the Voice
   section, with the speak options and *Speaking voice* staying where they
   are in the Sound section, drawn inactive while it is off. The other way
   is to move all four into the Voice section under it.
2. **A new install's default.** Recommended: off, so no model loads and
   nothing is asked for until voice is wanted. On would show the dialog
   at the first start.

## Amendment — 2026-12-07 22:37 EST: approved with the recommended answers

The owner approved this plan on 2026-12-07 ("yes, approve with the
recommended answers"). Section 5's open questions are settled as
recommended, which the body already says, so nothing in it changes:
*Voice* is the first row of the Voice section, and the speak options and
*Speaking voice* stay in the Sound section, drawn inactive while it is
off; a new install has *Voice* off. The status stays `Draft` until the
commit that implements step 1 sets `In implementation`.

## Amendment — 2026-12-07 22:47 EST: implementation started; the document is now immutable

Implementation has started with step 1, in the commit that sets `status:
In implementation`. This document is now immutable: it changes only on the
owner's explicit instruction. Departures are recorded in `CHANGES.md`
(22:47 EST).

## Amendment — 2026-12-07 22:39 EST: a correction to the previous amendment's time

The amendment headed "2026-12-07 22:47 EST: implementation started; the
document is now immutable" was written at 22:39 EST by the system clock,
and the `CHANGES.md` entry it names is the one whose heading says 22:47
EST, also written at 22:39 EST. Both headings' times were mistyped; their
text stands.

## Amendment — 2026-12-08 01:56 EST: implemented

The owner asked for this on 2026-12-08 ("yes, mark it Implemented").
Every step is done and its **Done when:** holds; the status is now
`Implemented`.

- Step 1: `8fadca9` (flankr-audio 0.6.0 on libvoicexn 0.4.2, tag
  `flankr-audio-v0.6.0`).
- Step 2: `537202f` (the models found in the shared voicexn folder, and
  the app's own copies moved there), checked on the S23.
- Step 3: `b57829d` (flankr-audio 0.6.1, `Ding`), `9a22098`
  (flankr-audio 0.6.2 on libmorph 0.13.3) and `72c04a2` (companion
  0.8.15, the *Voice* setting). On the S23, turning *Voice* off ended
  Android's recording, and turning it on again loaded the models and
  listened (`out/voice/20261208_01_voice_off_releases_mic/`).
- Step 4: `478ef3e` (companion 0.8.17, the *Enable voice models*
  dialog). On the Tab S9+ the dialog showed at start, opened the All
  files access page, and once access was granted the models loaded from
  the shared folder; with *Voice* off it didn't show
  (`out/voice/20261208_02_voice_models_dialog/`).

The departures are in `CHANGES.md` at 2026-12-07 22:47 and 23:16 EST and
2026-12-08 01:16 and 01:41 EST. The app's version went to 0.8.15 in step
3 and 0.8.17 in step 4, and 0.8.16 fixed the prompt's ✕ along the way.
