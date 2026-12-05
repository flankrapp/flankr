//! A `state.redb` and a `sessions.redb` written before libflankr's
//! `RemoteStore` open and read the same through `RemoteState`
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 4).
//!
//! `tests/fixtures/remote-state-0.8.16/` was written by flankr-companion
//! 0.8.16's code (flankr 2c9d7de, before `remote_state` changed), from a
//! throwaway example:
//!
//! - `state/remotes/21a0a66f5a04d11d/state.redb`: `RemoteState::open` for
//!   the remote `m4` (daemon key `[7; 32]`), then `set_agents` with the two
//!   agents below, `set_view`, `set_last_session` and
//!   `set_collapsed_workspaces`. `meta.created` is the time it ran.
//! - `sessions/sessions.redb`: the data plan's app-wide file, as
//!   `RemoteState::adopt_sessions` finds it, made with redb 4.4.0: a
//!   `sessions` table with `s1` = `kept`, then compacted.
//!
//! Git keeps no file modes, so each test copies its folder to one of its
//! own, with the modes the store gives (0700 and 0600).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use flankr_companion::remote_state::{SESSIONS_FILE, STATE_SCHEMA, StateMeta};
use flankr_companion::{KeptView, LastSession, RemoteState, ServerRecord};
use serde_json::json;

fn m4() -> ServerRecord {
    ServerRecord::new("m4", [7; 32], vec!["m4.tail1a2b3c.ts.net:7347".into()])
}

/// Copies `fixtures/remote-state-0.8.16/<name>` into a new folder.
fn copy_of(name: &str) -> tempfile::TempDir {
    fn copy(from: &Path, to: &Path) {
        if from.is_dir() {
            fs::create_dir(to).unwrap();
            fs::set_permissions(to, fs::Permissions::from_mode(0o700)).unwrap();
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                copy(&entry.path(), &to.join(entry.file_name()));
            }
        } else {
            fs::copy(from, to).unwrap();
            fs::set_permissions(to, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/remote-state-0.8.16")
        .join(name);
    let tmp = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(&src).unwrap() {
        let entry = entry.unwrap();
        copy(&entry.path(), &tmp.path().join(entry.file_name()));
    }
    tmp
}

#[test]
fn a_state_file_of_0_8_16_reads_the_same() {
    let data = copy_of("state");
    let r = m4();
    assert_eq!(r.id.to_string(), "21a0a66f5a04d11d");
    let state = RemoteState::open(data.path(), &r).unwrap();
    assert_eq!(
        state.path(),
        data.path().join("remotes/21a0a66f5a04d11d/state.redb")
    );
    // Opened as it was: the same meta, not written again.
    assert_eq!(
        state.meta().unwrap(),
        Some(StateMeta {
            remote: [7; 32],
            schema: STATE_SCHEMA,
            created: 1_796_512_201,
        })
    );
    let agents = serde_json::to_value(state.agents().unwrap().unwrap()).unwrap();
    assert_eq!(
        agents,
        json!([
            {"pane_id": "w1:p1", "name": "the flankr agent", "spoken": "the flankr agent",
             "agent": "claude", "project": "flankr", "tab_label": "17-fl", "tab_number": 17,
             "status": "idle", "focused": false},
            {"pane_id": "w2:p3", "name": "the docs agent", "spoken": "the docs agent",
             "agent": "codex", "project": "docs", "tab_label": "3-dc", "tab_number": 3,
             "status": "working", "focused": true}
        ])
    );
    let view: KeptView = serde_json::from_value(json!({
        "pane_id": "w1:p1", "session_id": "s1", "status": "idle",
        "kept_at": 1_796_000_100u64}))
    .unwrap();
    assert_eq!(state.view().unwrap(), Some(view));
    assert_eq!(
        state.last_session().unwrap(),
        Some(LastSession {
            pane_id: "w1:p1".into(),
            shown: 1_796_000_200,
        })
    );
    assert_eq!(state.collapsed_workspaces().unwrap(), ["w2", "w5"]);
}

#[test]
fn a_sessions_file_of_0_8_16_is_adopted_the_same() {
    let data = copy_of("sessions");
    let r = m4();
    RemoteState::adopt_sessions(data.path(), Some(&r)).unwrap();
    assert!(!data.path().join(SESSIONS_FILE).exists());
    let state = RemoteState::open(data.path(), &r).unwrap();
    let meta = state.meta().unwrap().unwrap();
    assert_eq!(meta.remote, [7; 32]);
    assert_eq!(meta.schema, STATE_SCHEMA);
    assert!(meta.created > 0);
    // Nothing of the companion's own was in it.
    assert_eq!(state.agents().unwrap(), None);
    assert_eq!(state.view().unwrap(), None);
    let mode = fs::metadata(state.path()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    // Its tables came with it.
    let path = state.path().to_path_buf();
    drop(state);
    const SESSIONS: redb::TableDefinition<&str, &str> = redb::TableDefinition::new("sessions");
    let db = redb::Database::open(&path).unwrap();
    let read = redb::ReadableDatabase::begin_read(&db).unwrap();
    let table = read.open_table(SESSIONS).unwrap();
    assert_eq!(table.get("s1").unwrap().unwrap().value(), "kept");
}
