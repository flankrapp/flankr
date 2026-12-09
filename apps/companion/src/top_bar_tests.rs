//! The top bar's connection dot in scripted runs of the whole app
//! (docs/design/20261207_03_TOP_BAR_STATUS_PLAN.md, step 1), as
//! `bottom_bar_tests` drives it: libmorph's scripted runs at the Galaxy
//! S24's size, the client's events given by the test, and the dot and its
//! tip read back from [`probe`]. Each run needs a GPU adapter; without one
//! it says so and passes.
//!
//! The app's clock is real time (15 fps).

use libcontrols::Rect;
use libmorph::script::{OutDir, Script, ScriptRun};
use libmorph::{GpuError, MorphError};

use flankr_companion::{Event, RemoteId, RemoteInfo};

use super::App;
use super::probe::{self, Probe};
use crate::titlebar::LinkState;

/// The update on which the sessions are given.
const READY: u32 = 4;
/// Frames before the first touch.
const SETTLE: u32 = 8;

/// A tap on `r`'s centre.
fn tap(r: Rect) -> String {
    let [x, y] = r.center();
    format!("touch 9 start {x} {y}\nframes 1\ntouch 9 end {x} {y}\nframes 4\n")
}

/// Paired and connected to m4 on update [`READY`], then `events` on
/// theirs; `script` run over it.
fn run(script: &str, events: Vec<(u32, Event)>) -> Option<Probe> {
    let dir = tempfile::tempdir().unwrap();
    let keys = dir.path().join("keys");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("settings.toml"), "voice_enabled = true\n").unwrap();
    let run = ScriptRun {
        spec: libmorph::libdevice::GALAXY_S24,
        out: OutDir::Exact(dir.path().join("out")),
        overlay: false,
        fallback_adapter: false,
        args: ["companion", "--keys", keys.to_str().unwrap()]
            .into_iter()
            .chain(["--data", data.to_str().unwrap()])
            .map(String::from)
            .collect(),
    };
    probe::take();
    probe::injected(u32::MAX);
    probe::speaking(u32::MAX);
    probe::inject(
        READY,
        Event::Remotes(vec![RemoteInfo {
            id: RemoteId([1; 8]),
            name: "m4".into(),
            host: "m4.tail.ts.net:7347".into(),
            fingerprint: "0101 0101".into(),
            paired_at: Some(1_761_600_000),
            active: true,
            online: true,
            fingerprint_hex: String::new(),
            fingerprint_words: String::new(),
            nickname: None,
            display_name: "m4".into(),
            last_session: None,
            collapsed_workspaces: Vec::new(),
        }]),
    );
    probe::inject(
        READY,
        Event::Connected {
            server: "m4".into(),
        },
    );
    probe::inject(READY, Event::Agents(Vec::new()));
    for (update, event) in events {
        probe::inject(update, event);
    }
    let script = Script::parse(script).unwrap();
    match libmorph::script::run::<App>(&script, run) {
        Err(MorphError::Gpu(GpuError::Adapter(error))) => {
            eprintln!("skipped: no GPU adapter ({error})");
            None
        }
        result => {
            result.unwrap();
            Some(probe::take())
        }
    }
}

fn dot(p: &Probe) -> (Rect, LinkState) {
    p.drawer.title_dot.expect("the dot on the overview")
}

/// 2.1.1 and 2.1.3: on the overview, at the left of the gear, green once
/// connected; amber after a disconnect with a retry, red with none.
#[test]
fn the_dot_follows_the_connection() {
    let Some(p) = run(&format!("frames {SETTLE}\n"), Vec::new()) else {
        return;
    };
    let (rect, state) = dot(&p);
    assert_eq!(state, LinkState::Connected);
    let gear = p
        .drawer
        .title_icons
        .iter()
        .find(|(id, _)| id == crate::menu::SETTINGS)
        .map(|&(_, r)| r)
        .expect("the gear");
    assert_eq!(rect.x + rect.w, gear.x);
    let retry = vec![(READY + 2, Event::Disconnected { retry_in_ms: 4000 })];
    let p = run(&format!("frames {SETTLE}\n"), retry).unwrap();
    assert_eq!(dot(&p).1, LinkState::Connecting);
    let none = vec![(READY + 2, Event::Disconnected { retry_in_ms: 0 })];
    let p = run(&format!("frames {SETTLE}\n"), none).unwrap();
    assert_eq!(dot(&p).1, LinkState::Failed);
}

/// 2.1.4: a tap on the dot shows the link's text; the next tap anywhere,
/// or 3 seconds, takes it away.
#[test]
fn a_tap_on_the_dot_shows_the_link_text() {
    let Some(p) = run(&format!("frames {SETTLE}\n"), Vec::new()) else {
        return;
    };
    let (rect, _) = dot(&p);
    assert_eq!(p.drawer.link_tip, None);
    let shown = run(&format!("frames {SETTLE}\n{}", tap(rect)), Vec::new()).unwrap();
    assert_eq!(shown.drawer.link_tip.as_deref(), Some("connected to m4"));
    // The next tap, on the title.
    let title = Rect::new(rect.x - 400.0, rect.y, 10.0, rect.h);
    let gone = run(
        &format!("frames {SETTLE}\n{}{}", tap(rect), tap(title)),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(gone.drawer.link_tip, None);
    // 3 s at 15 fps is 45 frames.
    let later = run(
        &format!("frames {SETTLE}\n{}frames 55\n", tap(rect)),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(later.drawer.link_tip, None);
}
