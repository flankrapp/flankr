//! One state database per remote (plan 20261028_01, decisions 14-18):
//! `<data dir>/remotes/<id>/state.redb`.
//!
//! In this plan the file holds one table, `meta`: `remote` (the remote's
//! public key in base64), `schema` (1) and `created` (Unix seconds). The
//! data plan's session tables (plan 20261023_09) go in this file when that
//! plan is built, capped per remote at 50 MB with least-recently-used
//! eviction and no session count (plan 20261028_01, the 13:06 EDT
//! amendment). It also holds `agents`: the remote's last agent list, as
//! JSON under `list`, kept so the list shows at once at the next start
//! (plan 20261028_03, the 2026-10-30 13:15 EDT amendment). Since 0.7.3,
//! `view`: under `view`, the last session's view as JSON ([`KeptView`]),
//! replaced each time the agent view closes or the app goes to the
//! background with it open (plan 20261023_03, the 2026-10-30 15:20 EDT
//! amendment, item 1); and `last_session`: under `last`, the last open
//! session's pane and when it was last shown ([`LastSession`]), deleted
//! when the agent view is closed back to the overview (plan 20261024_02,
//! the 2026-10-30 15:20 EDT amendment, item 3). Since 0.8.4, `drawer`:
//! under `collapsed`, the ids of the workspaces whose groups are collapsed
//! in the drawer, as a JSON list (plan 20261103_02, decision 3.4).
//!
//! The directories are made 0700 and a new file 0600 as they are created,
//! never loosened and then tightened (plan 20261028_01, the 14:37 EDT
//! amendment, item 4).
//!
//! Only the active remote's file is open, held by the `net` thread for the
//! life of its connection settings. It is closed (dropped) before its
//! directory is deleted.
//!
//! The store itself is libflankr's `RemoteStore`
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 4):
//! [`RemoteState`] wraps it with the same methods as before, and keeps the
//! view ([`KeptView`]) in the table `view` through the store's `get` and
//! `set`.

use std::path::{Path, PathBuf};

use libflankr::remote_state::RemoteStore;

use crate::keys::{RemoteId, Remotes, ServerRecord};
use crate::view::KeptView;

/// The session last open on a remote: moved to libflankr's `remote_state`
/// (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 3).
pub use libflankr::remote_state::LastSession;
/// The layout of `state.redb`, its file names and what `meta` says:
/// libflankr's, as they were here.
pub use libflankr::remote_state::{SESSIONS_FILE, STATE_FILE, STATE_SCHEMA, StateMeta};

// The tests' own: modes are checked on the files the store makes.
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::os::unix::fs::PermissionsExt;

/// The table and key of the last session's view.
pub(crate) const VIEW: &str = "view";

/// A remote's open state database. Dropping it closes the file.
pub struct RemoteState {
    store: RemoteStore,
}

impl std::fmt::Debug for RemoteState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteState")
            .field("path", &self.store.path())
            .field("id", &self.store.id())
            .finish()
    }
}

impl RemoteState {
    /// `<data dir>/remotes/`.
    pub fn remotes_dir(data_dir: &Path) -> PathBuf {
        RemoteStore::remotes_dir(data_dir)
    }

    /// `<data dir>/remotes/<id>/`.
    pub fn dir(data_dir: &Path, id: RemoteId) -> PathBuf {
        RemoteStore::dir(data_dir, id)
    }

    /// `<data dir>/remotes/<id>/state.redb`.
    pub fn file(data_dir: &Path, id: RemoteId) -> PathBuf {
        RemoteStore::file(data_dir, id)
    }

    /// Opens or creates `remote`'s database, writing `meta` into a new
    /// one. A file whose `meta.remote` names another key is deleted (it
    /// holds another daemon's data) and a fresh one made.
    pub fn open(data_dir: &Path, remote: &ServerRecord) -> Result<RemoteState, String> {
        RemoteStore::open(data_dir, remote).map(|store| RemoteState { store })
    }

    /// The remote this database is for.
    pub fn id(&self) -> RemoteId {
        self.store.id()
    }

    pub fn path(&self) -> &Path {
        self.store.path()
    }

    /// The `meta` table, or `None` if it was never written.
    pub fn meta(&self) -> Result<Option<StateMeta>, String> {
        self.store.meta()
    }

    /// The remote's last agent list as kept, or `None` if none was (or
    /// what was kept no longer reads).
    pub fn agents(&self) -> Result<Option<Vec<libflankr_proto::common::AgentInfo>>, String> {
        self.store.agents()
    }

    /// Keeps `agents` as the remote's last agent list, replacing the one
    /// before.
    pub fn set_agents(&self, agents: &[libflankr_proto::common::AgentInfo]) -> Result<(), String> {
        self.store.set_agents(agents)
    }

    /// The last session's view as kept, or `None` if none was (or what was
    /// kept no longer reads). Added in 0.7.3.
    pub fn view(&self) -> Result<Option<KeptView>, String> {
        self.store.get(VIEW, VIEW)
    }

    /// Keeps `view` as the last session's view, replacing the one before.
    /// Added in 0.7.3.
    pub fn set_view(&self, view: &KeptView) -> Result<(), String> {
        self.store.set(VIEW, VIEW, view)
    }

    /// The last open session, or `None`. Added in 0.7.3.
    pub fn last_session(&self) -> Result<Option<LastSession>, String> {
        self.store.last_session()
    }

    /// Keeps `last` as the last open session, or with `None` deletes it.
    /// Added in 0.7.3.
    pub fn set_last_session(&self, last: Option<&LastSession>) -> Result<(), String> {
        self.store.set_last_session(last)
    }

    /// The ids of the workspaces whose drawer groups are collapsed; none
    /// if none were kept (plan 20261103_02, decision 3.4). Added in 0.8.4.
    pub fn collapsed_workspaces(&self) -> Result<Vec<String>, String> {
        self.store.collapsed_workspaces()
    }

    /// Keeps `workspaces` as the collapsed groups, replacing those before;
    /// an empty list deletes the entry. Added in 0.8.4.
    pub fn set_collapsed_workspaces(&self, workspaces: &[String]) -> Result<(), String> {
        self.store.set_collapsed_workspaces(workspaces)
    }

    /// Deletes `<data dir>/remotes/<id>/`, which must not be open. Nothing
    /// there is not an error.
    pub fn delete(data_dir: &Path, id: RemoteId) -> Result<(), String> {
        RemoteStore::delete_dir(data_dir, id)
    }

    /// Deletes every directory under `<data dir>/remotes/` that has no
    /// entry in `remotes` (decision 22: one left by a delete that failed),
    /// and any `state.redb.mismatch-*` file an older build left in a
    /// listed one. Returns the ids of the directories deleted.
    pub fn sweep(data_dir: &Path, remotes: &Remotes) -> Vec<String> {
        RemoteStore::sweep(data_dir, remotes)
    }

    /// Moves the data plan's app-wide `<data dir>/sessions.redb`, if there
    /// is one, into the active remote's directory as its `state.redb`,
    /// after writing `meta` into it; with no active remote it is deleted
    /// (decision 18). The active remote's own file, if any, is replaced:
    /// in this plan it holds only `meta`.
    pub fn adopt_sessions(data_dir: &Path, active: Option<&ServerRecord>) -> Result<(), String> {
        RemoteStore::adopt_sessions(data_dir, active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(n: u8) -> ServerRecord {
        ServerRecord::new(format!("m{n}"), [n; 32], vec!["127.0.0.1:7347".into()])
    }

    #[test]
    fn the_agent_list_is_kept_and_read_back_after_reopening() {
        let data = tempfile::tempdir().unwrap();
        let r = remote(1);
        let state = RemoteState::open(data.path(), &r).unwrap();
        assert_eq!(state.agents().unwrap(), None);
        let list: Vec<libflankr_proto::common::AgentInfo> = serde_json::from_value(
            serde_json::json!([{"pane_id": "w1:p1", "name": "the flankr agent",
                "spoken": "the flankr agent", "agent": "claude", "project": "flankr",
                "tab_label": "17-fl", "tab_number": 17, "status": "idle", "focused": false}]),
        )
        .unwrap();
        state.set_agents(&list).unwrap();
        drop(state);
        let again = RemoteState::open(data.path(), &r).unwrap();
        assert_eq!(again.agents().unwrap(), Some(list));
        // Replaced, not added to.
        again.set_agents(&[]).unwrap();
        assert_eq!(again.agents().unwrap(), Some(Vec::new()));
    }

    #[test]
    fn the_view_and_the_last_session_are_kept_and_read_back_after_reopening() {
        let data = tempfile::tempdir().unwrap();
        let r = remote(1);
        let state = RemoteState::open(data.path(), &r).unwrap();
        assert_eq!(state.view().unwrap(), None);
        assert_eq!(state.last_session().unwrap(), None);
        let view: KeptView = serde_json::from_value(serde_json::json!({
            "pane_id": "w1:p1", "session_id": "s1", "status": "idle",
            "kept_at": 1_793_400_000u64}))
        .unwrap();
        state.set_view(&view).unwrap();
        let last = LastSession {
            pane_id: "w1:p1".into(),
            shown: 1_793_400_000,
        };
        state.set_last_session(Some(&last)).unwrap();
        drop(state);
        let again = RemoteState::open(data.path(), &r).unwrap();
        assert_eq!(again.view().unwrap(), Some(view));
        assert_eq!(again.last_session().unwrap(), Some(last));
        // Closed back to the overview: deleted; the view stays.
        again.set_last_session(None).unwrap();
        assert_eq!(again.last_session().unwrap(), None);
        assert!(again.view().unwrap().is_some());
        // Nothing to delete: not an error.
        again.set_last_session(None).unwrap();
    }

    #[test]
    fn the_collapsed_workspaces_are_kept_and_read_back_after_reopening() {
        let data = tempfile::tempdir().unwrap();
        let r = remote(1);
        let state = RemoteState::open(data.path(), &r).unwrap();
        assert!(state.collapsed_workspaces().unwrap().is_empty());
        state
            .set_collapsed_workspaces(&["w2".into(), "w5".into()])
            .unwrap();
        drop(state);
        let again = RemoteState::open(data.path(), &r).unwrap();
        assert_eq!(again.collapsed_workspaces().unwrap(), ["w2", "w5"]);
        // Replaced, and none deletes it.
        again.set_collapsed_workspaces(&["w5".into()]).unwrap();
        assert_eq!(again.collapsed_workspaces().unwrap(), ["w5"]);
        again.set_collapsed_workspaces(&[]).unwrap();
        assert!(again.collapsed_workspaces().unwrap().is_empty());
        again.set_collapsed_workspaces(&[]).unwrap();
    }

    #[test]
    fn meta_is_written_once_and_read_back() {
        let data = tempfile::tempdir().unwrap();
        let r = remote(1);
        let state = RemoteState::open(data.path(), &r).unwrap();
        let path = data
            .path()
            .join("remotes")
            .join(r.id.to_string())
            .join("state.redb");
        assert_eq!(state.path(), path);
        assert!(path.exists());
        let meta = state.meta().unwrap().expect("meta");
        assert_eq!(meta.remote, r.public_key);
        assert_eq!(meta.schema, STATE_SCHEMA);
        assert!(meta.created > 0);
        drop(state);
        // Reopened: the same meta, not written again.
        let again = RemoteState::open(data.path(), &r).unwrap();
        assert_eq!(again.meta().unwrap(), Some(meta));
        let dir_mode = fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        let file_mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600);
    }

    #[test]
    fn the_sweep_deletes_mismatch_files_left_in_listed_directories() {
        let data = tempfile::tempdir().unwrap();
        let kept = remote(1);
        drop(RemoteState::open(data.path(), &kept).unwrap());
        let dir = RemoteState::dir(data.path(), kept.id);
        fs::write(dir.join("state.redb.mismatch-1793188800"), b"old").unwrap();
        fs::write(dir.join("other"), b"kept").unwrap();
        let remotes = Remotes {
            active: Some(kept.id),
            list: vec![kept.clone()],
        };
        assert!(RemoteState::sweep(data.path(), &remotes).is_empty());
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["other", "state.redb"]);
    }

    #[test]
    fn a_closed_file_can_be_deleted_and_made_again() {
        let data = tempfile::tempdir().unwrap();
        let r = remote(1);
        let state = RemoteState::open(data.path(), &r).unwrap();
        drop(state);
        RemoteState::delete(data.path(), r.id).unwrap();
        assert!(!RemoteState::dir(data.path(), r.id).exists());
        // Nothing there: not an error.
        RemoteState::delete(data.path(), r.id).unwrap();
        let state = RemoteState::open(data.path(), &r).unwrap();
        assert!(state.meta().unwrap().is_some());
    }

    #[test]
    fn the_sweep_deletes_directories_no_remote_lists() {
        let data = tempfile::tempdir().unwrap();
        let kept = remote(1);
        let orphan = remote(2);
        drop(RemoteState::open(data.path(), &kept).unwrap());
        drop(RemoteState::open(data.path(), &orphan).unwrap());
        fs::create_dir_all(RemoteState::remotes_dir(data.path()).join("junk")).unwrap();
        let remotes = Remotes {
            active: Some(kept.id),
            list: vec![kept.clone()],
        };
        let mut swept = RemoteState::sweep(data.path(), &remotes);
        swept.sort();
        let mut expected = vec![orphan.id.to_string(), "junk".to_string()];
        expected.sort();
        assert_eq!(swept, expected);
        assert!(RemoteState::dir(data.path(), kept.id).exists());
        assert!(!RemoteState::dir(data.path(), orphan.id).exists());
        // No remotes/ at all: nothing to do.
        let empty = tempfile::tempdir().unwrap();
        assert!(RemoteState::sweep(empty.path(), &remotes).is_empty());
    }
}
