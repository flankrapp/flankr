//! `FileKeyStore` opens the key files flankr-companion 0.8.16 wrote
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 3).
//!
//! `tests/fixtures/keys-0.8.16/` was written by flankr-companion 0.8.16's
//! `FileKeyStore` (flankr bc670b7, before `keys` moved): `set_remotes`
//! with the two remotes below, then `generate_static_key` for each
//! record's `key_name`. The public keys asserted here are the ones it
//! printed. Git keeps no file modes, so the files are copied to a folder
//! of their own with the modes the store gave them (0700 and 0600).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libflankr::keys::{FileKeyStore, KeyStore, LEGACY_KEY_NAME, RemoteId};

fn copy_of_fixture() -> (tempfile::TempDir, FileKeyStore) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys-0.8.16");
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("keys");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    for name in ["key", "key.cfdabe15f84d1296", "remotes.toml"] {
        let to = dir.join(name);
        fs::copy(src.join(name), &to).unwrap();
        fs::set_permissions(&to, fs::Permissions::from_mode(0o600)).unwrap();
    }
    (tmp, FileKeyStore::new(dir))
}

fn public(keys: &mut FileKeyStore, key_name: &str) -> String {
    let key = keys.static_key(key_name).unwrap().expect(key_name);
    STANDARD.encode(key.public())
}

#[test]
fn the_key_files_of_0_8_16_open_unchanged() {
    let (_tmp, mut keys) = copy_of_fixture();
    let remotes = keys.remotes().unwrap();

    let m4: RemoteId = "21a0a66f5a04d11d".parse().unwrap();
    let macbook: RemoteId = "cfdabe15f84d1296".parse().unwrap();
    assert_eq!(remotes.active, Some(macbook));
    assert_eq!(remotes.list.len(), 2);

    let a = remotes.get(m4).unwrap();
    assert_eq!(a.name, "m4");
    assert_eq!(a.public_key, [7; 32]);
    assert_eq!(
        a.addresses,
        ["m4.tail1a2b3c.ts.net:7347", "100.64.0.4:7347"]
    );
    assert_eq!(a.session_id.as_deref(), Some("companion:s23"));
    assert_eq!(a.paired_at, None);
    assert_eq!(a.key_name, LEGACY_KEY_NAME);
    assert_eq!(a.nickname, None);

    let b = remotes.get(macbook).unwrap();
    assert_eq!(b.name, "macbook");
    assert_eq!(b.public_key, [9; 32]);
    assert_eq!(b.addresses, ["macbook.tail1a2b3c.ts.net:7347"]);
    assert_eq!(b.paired_at, Some(1_796_000_000));
    assert_eq!(b.key_name, macbook.key_name());
    assert_eq!(b.nickname.as_deref(), Some("Laptop"));

    assert_eq!(
        public(&mut keys, LEGACY_KEY_NAME),
        "TkZwQ87sgLfD1ZaWIT7zsuPMz1ceBHhRyCx3yzcJ9Fo="
    );
    assert_eq!(
        public(&mut keys, &macbook.key_name()),
        "nnfpEBn9igf8b2JCbK7mlWRoU1K+pwA20F657QCubXA="
    );

    // Reading left the list as 0.8.16 wrote it.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys-0.8.16");
    assert_eq!(
        fs::read_to_string(keys.dir().join("remotes.toml")).unwrap(),
        fs::read_to_string(src.join("remotes.toml")).unwrap()
    );
}
