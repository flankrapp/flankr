//! The voice models in the shared voicexn folder
//! (docs/design/20261207_02_VOICE_SETTING_AND_SHARED_MODELS_PLAN.md, 2.3
//! to 2.5).
//!
//! - [`roots`] says where the models are looked for, in order:
//!   `VOICEXN_MODELS`, `--models` on the desktop, the shared root, and the
//!   app's own folder.
//! - [`shared_root`] is the shared root: on Android
//!   `<external storage>/voicexn/models`, only while All files access is
//!   granted; on the desktop libvoicexn's desktop root.
//! - [`migrate_own`] moves the models in the app's own folder into the
//!   shared root, with libvoicexn's `models::migrate`, which checks each
//!   SHA-256 and deletes only the files it moved. [`spawn_migration`] runs
//!   it on a thread of its own.
//!
//! The app writes nothing on shared storage outside the voicexn folder
//! (2.5): everything here writes under the shared root it is given, and
//! deletes only in the app's own folder.

use std::path::{Path, PathBuf};

use flankr_audio::libvoicexn::config::SttQuant;
use flankr_audio::libvoicexn::models::{self, ModelRoots, ModelSpec, PHONON_31M_EN, STT_1B_EN_FR};
use libmorph::{AllFilesAccess, MorphContext};

/// All files access now: `NotRequired` on the desktop. An error (a build
/// without the permission, or Android 10) is logged and read as
/// `Missing`.
pub fn access(ctx: &MorphContext) -> AllFilesAccess {
    ctx.all_files_access().unwrap_or_else(|e| {
        log::warn!("models: all files access: {e}");
        AllFilesAccess::Missing
    })
}

/// The shared root for `access`: on Android, `voicexn/models` on the
/// primary shared volume while access is `Granted`, else none; on the
/// desktop, libvoicexn's desktop root.
pub fn shared_root(ctx: &MorphContext, access: AllFilesAccess) -> Option<PathBuf> {
    if cfg!(target_os = "android") {
        android_root(ctx.external_storage_dir().as_deref(), access)
    } else {
        models::desktop_shared_root()
    }
}

/// Android's shared root under `external`, only with access `Granted`.
fn android_root(external: Option<&Path>, access: AllFilesAccess) -> Option<PathBuf> {
    let external = external?;
    (access == AllFilesAccess::Granted).then(|| models::android_shared_root(external))
}

/// The roots, in the order they are tried (2.3): `VOICEXN_MODELS`, then
/// `explicit` (`--models`, the desktop), then `shared`, then `own`, the
/// app's own folder.
pub fn roots(explicit: Option<&Path>, shared: Option<&Path>, own: Option<&Path>) -> ModelRoots {
    let mut roots = ModelRoots::from_env();
    if let Some(dir) = explicit {
        roots = roots.explicit(dir);
    }
    if let Some(dir) = shared {
        roots = roots.shared(dir);
    }
    if let Some(dir) = own {
        roots = roots.app(dir);
    }
    roots
}

/// The models and the files of each that the app loads: Phonon whole, and
/// STT with the files of `quant`.
fn wanted(quant: SttQuant) -> [(&'static ModelSpec, Vec<&'static str>); 2] {
    [
        (&PHONON_31M_EN, PHONON_31M_EN.all_files()),
        (&STT_1B_EN_FR, STT_1B_EN_FR.needed_for(quant)),
    ]
}

/// What one model's migration did.
#[derive(Debug, PartialEq, Eq)]
pub enum Moved {
    /// Moved into the shared root, at this folder.
    Moved(&'static str, PathBuf),
    /// Not in the app's own folder: nothing to move.
    NotHere(&'static str),
    /// Left in the app's own folder, for this reason.
    Failed(&'static str, String),
}

/// Moves each model complete in `own`, the app's own folder, into
/// `shared` (2.4). Each is copied, its SHA-256 checked, and only the files
/// moved are deleted from `own`; on a failure the app's copy is kept.
pub fn migrate_own(own: &Path, shared: &Path, quant: SttQuant) -> Vec<Moved> {
    let roots = ModelRoots::default().app(own);
    wanted(quant)
        .into_iter()
        .map(|(spec, needed)| match roots.find(spec, &needed) {
            Err(_) => Moved::NotHere(spec.name),
            Ok(found) => match models::migrate(&found, shared, spec, &needed) {
                Ok(dir) => Moved::Moved(spec.name, dir),
                Err(e) => {
                    log::error!("models: {}: not moved: {e}", spec.name);
                    Moved::Failed(spec.name, e)
                }
            },
        })
        .collect()
}

/// [`migrate_own`] on a thread named `migrate`; the session keeps running
/// on the copies it opened (2.4).
pub fn spawn_migration(own: PathBuf, shared: PathBuf, quant: SttQuant) {
    let spawned = std::thread::Builder::new()
        .name("migrate".into())
        .spawn(move || {
            for moved in migrate_own(&own, &shared, quant) {
                log::info!("models: {moved:?}");
            }
        });
    if let Err(e) = spawned {
        log::error!("models: no migration thread: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    /// A copy of `spec` in `root` for `needed`, with real contents of the
    /// right size: zeros, whose SHA-256 is not the manifest's, so only the
    /// small model below is migrated for real.
    fn small_files(root: &Path) {
        let dir = root.join("phonon-31m-en");
        std::fs::create_dir_all(dir.join("voices")).unwrap();
        for f in PHONON_31M_EN.files {
            let file = std::fs::File::create(dir.join(f.path)).unwrap();
            file.set_len(f.size).unwrap();
        }
        std::fs::write(dir.join("voices").join("Alfie.safetensors"), "v").unwrap();
    }

    /// Every path under `root` with its size and modification time.
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, (u64, SystemTime)> {
        let mut out = BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let meta = std::fs::symlink_metadata(&path).unwrap();
                out.insert(path.clone(), (meta.len(), meta.modified().unwrap()));
                if meta.is_dir() {
                    stack.push(path);
                }
            }
        }
        out
    }

    #[test]
    fn the_shared_root_is_left_out_without_access() {
        let ext = Path::new("/storage/emulated/0");
        assert_eq!(android_root(Some(ext), AllFilesAccess::Missing), None);
        assert_eq!(android_root(None, AllFilesAccess::Granted), None);
        assert_eq!(
            android_root(Some(ext), AllFilesAccess::Granted),
            Some(ext.join("voicexn").join("models"))
        );
        let own = Path::new("/data/own");
        let roots = roots(None, None, Some(own));
        let kinds: Vec<_> = roots.roots().iter().map(|(k, _)| *k).collect();
        assert!(!kinds.contains(&models::RootKind::Shared), "{kinds:?}");
    }

    #[test]
    fn the_roots_are_in_order() {
        let roots = roots(
            Some(Path::new("/x")),
            Some(Path::new("/s")),
            Some(Path::new("/o")),
        );
        let tail: Vec<_> = roots.roots().iter().rev().take(3).collect();
        assert_eq!(*tail[0], (models::RootKind::App, PathBuf::from("/o")));
        assert_eq!(*tail[1], (models::RootKind::Shared, PathBuf::from("/s")));
        assert_eq!(*tail[2], (models::RootKind::Explicit, PathBuf::from("/x")));
    }

    /// 2.5: a migration into a stand-in for shared storage, with other
    /// folders and files on it, leaves every path outside `voicexn/` as it
    /// was, by name, size and modification time.
    #[test]
    fn nothing_outside_the_voicexn_folder_changes() {
        let t = tempfile::tempdir().unwrap();
        let external = t.path().join("external");
        for (path, text) in [
            ("DCIM/Camera/photo.jpg", "jpeg"),
            ("Download/notes.txt", "notes"),
            ("Music/song.mp3", "mp3"),
            ("voicexnother/keep.txt", "not voicexn"),
        ] {
            let p = external.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let shared = android_root(Some(&external), AllFilesAccess::Granted).unwrap();
        let own = t.path().join("own");
        small_files(&own);
        let outside = |snap: BTreeMap<PathBuf, (u64, SystemTime)>| {
            let voicexn = external.join("voicexn");
            snap.into_iter()
                .filter(|(p, _)| !p.starts_with(&voicexn))
                .collect::<BTreeMap<_, _>>()
        };
        let before = outside(snapshot(&external));

        // The zeros' hashes are wrong, so the copy is refused after it was
        // staged, under voicexn/, and the app's copy is kept.
        let moved = migrate_own(&own, &shared, SttQuant::Q4k);
        assert!(
            matches!(&moved[0], Moved::Failed("phonon-31m-en", why) if why.contains("SHA-256")),
            "{moved:?}"
        );
        assert_eq!(moved[1], Moved::NotHere("stt-1b-en_fr"));
        assert!(
            own.join("phonon-31m-en")
                .join("default-voice.safetensors")
                .is_file()
        );

        assert_eq!(outside(snapshot(&external)), before);
        assert!(
            models::partial_dir(&shared).is_dir(),
            "the copy was staged under voicexn/"
        );
        assert!(
            shared.starts_with(external.join("voicexn")),
            "{}",
            shared.display()
        );
    }
}
