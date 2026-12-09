---
title: Plugin extension points, plugin halves from other crates registered through a callback, and a plugin's drawer
date: 2026-12-08
status: In implementation
covers:
  - "The daemon's extension point: `flankr::plugins::registry::extend`,
    a callback that adds daemon halves after the built-in ones, and the
    command line moved into `flankr::cli` so another binary can register
    first and then run it"
  - "The app's extension point: `companion::ext::extend` and
    `companion::ext::Registry`, which add device halves after the
    built-in ones, with `companion::run` and `companion::android_run`
    so another binary or library can register first and then start the
    app"
  - "The build scripts taking the package to build: `install.sh`'s
    `FLANKR_PACKAGE` and `android.sh`'s `--package`, with `build.rs`
    naming the Android library from `COMPANION_LIB_NAME`"
  - "A plugin's drawer: `Opens::Drawer` (`\"drawer\"` on the wire), its
    title icon right of the ≡, a second drawer from the left that the
    half draws (`ViewKind::Drawer`), and `PluginOut::preview`, which
    asks the app to open the built-in preview"
  - "Not covered: any plugin that uses these; plugins loaded at run time;
    a change to what the built-in plugins do"
sources:
  - "The owner, 2026-12-08, asking that plugins can be built in crates of their own and registered through a callback, and then, verbatim: \"approve the plugin plan we just discussed and start implementing it\""
  - "flankr at 127e9a3 (branch main-terminal; app 0.8.21, daemon 0.12.19), read 2026-12-08: src/lib.rs (the root crate is a library, every module public), src/main.rs (1106 lines, `main` at line 953), src/plugins/mod.rs (`Plugin`, `Opens` with `Modal`, `Card` and `Menu`), src/plugins/registry.rs (`declared_with`, `check`), scripts/install.sh (`cargo build --release -p flankr`); apps/companion/Cargo.toml (`[lib] crate-type = [\"cdylib\", \"rlib\"]`, no features), apps/companion/src/main.rs (`libmorph::run::<companion::App>()`), apps/companion/src/lib.rs (`#[unsafe(no_mangle)] fn android_main` at line 6664), apps/companion/src/plugins/mod.rs (`DevicePlugin`, `PluginOut`, `ViewKind` with `Modal` and `Card`, `Plugins::builtin`), apps/companion/src/titlebar.rs (`registered`, `Bar`), apps/companion/src/drawer.rs (`AppDrawer` on libcontrols' `DrawerLayout`, `drawer_theme`), apps/companion/src/preview/ (`Preview::open`), apps/companion/build.rs (`.lib_name(\"companion\")`), apps/companion/scripts/android.sh (`-p companion --lib`)"
related:
  - "docs/design/20261028_04_PLUGINS_PLAN.md (In implementation): the plugin model, its two halves, `Opens`, and the title icons of its 22:03 EDT amendment"
  - "docs/design/20261028_03_SESSION_DRAWER_PLAN.md (In implementation): the session drawer and its ≡, which a plugin's drawer stands beside"
  - "docs/design/20261028_05_BINARY_FILES_PLAN.md (In implementation): the built-in preview that `PluginOut::preview` opens"
---

# Plugin extension points

## 1. Why

Both halves of every plugin are compiled in, and each list is fixed in
code: `registry::declared_with` in the daemon and `Plugins::builtin()` in
the app, both Planning and Policy. A plugin kept in a crate of its own,
outside these two, has no way in: it depends on `flankr` or `companion`
for the traits it implements, so they cannot depend on it. This plan
adds a callback each crate calls at start-up, so a crate that depends on
them can register its halves and then start the daemon or the app. It
also adds the one surface a plugin needs that it cannot draw today: a
drawer of its own.

## 2. Findings (read 2026-12-08)

1. **Both crates are libraries.** `flankr` has `src/lib.rs` with every
   module public. Its command line is in `src/main.rs`, which holds
   `parse_args`, `serve`, `pair`, `ctl`, `tasks` and `main`.
   `companion` is a `cdylib` and an `rlib`. Its `src/main.rs` calls
   `libmorph::run::<companion::App>()`, and its Android entry,
   `#[unsafe(no_mangle)] fn android_main`, is in `src/lib.rs`.
2. **A second Android library cannot link `companion` as it is.** It
   would also link `companion`'s `android_main`, a duplicate symbol.
   The library Android loads is named by `build.rs`
   (`.lib_name("companion")`), and `android.sh` builds it with
   `-p companion --lib`.
3. **The surfaces.** A device half draws `ViewKind::Modal` and
   `ViewKind::Card`. The daemon's `Opens` has `Modal`, `Card` and `Menu`.
   On the wire, `PluginMenuItem.opens` is a string, so a new value needs
   no libflankr_proto change.
4. **The title icons.** A plugin item with an `icon` becomes one of the
   right-hand icons (`titlebar::registered`, placed by `Bar::new` from the
   ⋮), each 42 pt square. The ≡ (`drawer::Menu`, 44 pt) is at the left.
5. **The drawer.** `AppDrawer` wraps one libcontrols `DrawerLayout` on
   `DrawerEdge::Left`, sized by `drawer_theme` (85% of the width, at most
   360 pt). It is opened only by the ≡ and closed by the scrim, Back or a
   choice.

## 3. Decisions

1. **The daemon's extension point** (root crate `flankr`):
   - `pub fn flankr::plugins::registry::extend(add: fn() -> Vec<Arc<dyn
     Plugin>>)` appends `add` to a private
     `static EXTRA: Mutex<Vec<fn() -> Vec<Arc<dyn Plugin>>>>`.
     `declared_with` appends what each `add` returns after Planning and
     Policy, in the order they were registered. `check` drops a plugin
     whose namespace or tool names clash, and logs why, as it does
     today.
   - The command line moves from `src/main.rs` to a new public module
     `src/cli.rs` as it is, with `pub fn main() -> Result<(), Box<dyn
     std::error::Error>>`, and `src/main.rs`'s tests move with it.
     `src/main.rs` becomes `fn main() -> … { flankr::cli::main() }`.
   - `scripts/install.sh` builds `-p "${FLANKR_PACKAGE:-flankr}"
     --bin flankr`. Nothing else in it changes.
   - Nothing the person running `flankr` sees changes, so the daemon's
     version does not (FLANKR RULE 2).
2. **The app's extension point** (`apps/companion`):
   - A new module `companion::ext` with:
     - `pub struct Registry`, with `pub fn plugin(&mut self, half:
       Box<dyn DevicePlugin>)`;
     - `pub fn extend(add: fn(&mut Registry))`, which appends `add` to a
       private `static EXTRA: Mutex<Vec<fn(&mut Registry)>>`;
     - re-exports of what a half needs: `DevicePlugin`, `PluginOut`,
       `ViewKind`, `PluginMessage`, `Build` and `Screen`, and from
       libcontrols and libmsdf the `DrawContext`, `Rect`, `PopupRow` and
       `DrawList` the trait's methods take.
   - `Plugins::builtin()` appends the halves each registered `add` gives
     after Planning and Policy. A half whose namespace is already listed
     is dropped, and the drop is logged.
   - `pub fn companion::run() -> Result<(), libmorph::MorphError>`, in
     `src/lib.rs`, runs `libmorph::run::<App>()`. `src/main.rs` keeps its
     logger and calls it.
   - The body of `android_main` moves to `pub fn
     companion::android_run(app: libmorph::AndroidApp)`. The
     `#[unsafe(no_mangle)] fn android_main` that calls it is built only
     with a new feature, `android-entry`. That feature is in the crate's
     `default` features, so a plain build is as today. A library that
     links `companion` with `default-features = false` gives its own
     `android_main`.
   - `build.rs` names the Android library from the environment variable
     `COMPANION_LIB_NAME`, `companion` when unset. `android.sh` takes
     `--package <name>`, `companion` by default. It builds `-p <name>
     --lib` and sets `COMPANION_LIB_NAME` to that package's library name,
     its `-` replaced by `_`.
   - Nothing the user sees changes, so the app's version does not
     (FLANKR RULE 1).
3. **A plugin's drawer** (the root crate and `apps/companion`):
   - **`Opens::Drawer`**, `"drawer"` on the wire, in the daemon's
     `Opens`. The plugins plan's checks treat it like the other values.
   - **Its icon.** A plugin item with `opens: "drawer"` and an `icon` is
     not one of the right-hand icons (`titlebar::registered` leaves it
     out). It is drawn as a 42 pt square target immediately right of the
     ≡'s target, centred on its line, in the title's text colour, and the
     title's text starts after it. It shows on the screens its item's
     `screens` names, while the plugin is available and enabled. When
     more than one plugin has such an item, only the first registered
     one has an icon, and the others are logged once.
   - **`ViewKind::Drawer`.** The icon's tap opens a second libcontrols
     `DrawerLayout`, `PluginDrawer` in `apps/companion/src/drawer/
     plugin.rs`, on `DrawerEdge::Left` with `drawer_theme`, the same
     scrim and corner as the session drawer. Its content is the half's
     `height`, `draw` and `tap` for `ViewKind::Drawer`, in a libcontrols
     `ScrollPane`. Only one of the two drawers is open at a time: opening
     either closes the other at once (`close_now`). Back and the scrim
     close it, and the half's `close` is called.
   - **`PluginOut::preview(path: &str, session: &str, root:
     Option<&str>)`** asks the app to open the built-in preview, as
     `Preview::open(Target::File(path), session, root)` does for a path in
     a transcript card. If the plugin's drawer is open, it closes at once
     first.
   - The session drawer's code does not change.
   - The drawer only shows when a plugin uses it, and the built-in
     plugins do not, so the app's version does not change.

## 4. Steps

Each step is one package per commit (Critical Rule 3.1).

1. **The daemon's extension point** (decision 1). **Done when:**
   - `cargo fmt -p flankr -- --check`, `cargo clippy -p flankr
     --all-targets` and `cargo test -p flankr` pass;
   - a test registers a fake plugin through `extend`, and `declared_with`
     lists it after Planning and Policy, while a second fake with
     Planning's namespace is dropped by `check`;
   - on the Mac mini, after `install.sh --features vpn-bitmot
     --restart`, `flankr --version` and `flankr tasks` behave as before.
2. **The app's extension point** (decision 2). **Done when:**
   - `cargo fmt -p companion -- --check`, `cargo clippy -p companion
     --all-targets` and `cargo test -p companion` pass;
   - a test registers a fake half through `extend`, and
     `Plugins::builtin()` lists it after Planning and Policy, while a
     second fake with Planning's namespace is dropped;
   - `android.sh --install` with no `--package` installs an APK that
     starts on the S23 as before.
3. **A plugin's drawer** (decision 3): `Opens::Drawer` in the root crate,
   then the app's half in `apps/companion`, each in its own commit.
   **Done when:**
   - the checks of steps 1 and 2 pass;
   - with a fake half whose item opens a drawer, tests show that:
     - its icon is placed right of the ≡ and left out of the right-hand
       icons;
     - a tap opens the plugin's drawer with the half's content;
     - opening the session drawer closes it, and the other way round;
     - `PluginOut::preview` opens the preview and closes the drawer;
   - `drawer_tests.rs` passes unchanged.

## Amendment — 2026-12-08 20:46 EST: implementation started

Implementation has started with step 1, and this document is now
immutable (Critical Rule 1.5). It changes only on the owner's explicit
instruction. The owner approved it on 2026-12-08 ("approve the plugin
plan we just discussed and start implementing it").
