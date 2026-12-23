//! Each step runs a fresh process. Only synthetic fixtures leave the test binary.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
};
use tempfile::TempDir;

const APP: &str = env!("CARGO_BIN_EXE_hearth");
const RECOVER: &str = env!("CARGO_BIN_EXE_hearth-recover");
const OWNER: &[&str] = &["--store", "home.sqlite", "--key", "alex.key"];
const READER: &[&str] = &["--store", "home.sqlite", "--key", "bea.key"];
const NEW: &[&str] = &["--store", "new.sqlite", "--key", "new.key"];

struct Home(TempDir);

fn execute(root: &Path, prefix: &[&str], args: &[&str]) -> Output {
    let bin = if prefix.is_empty() { RECOVER } else { APP };
    Command::new(bin)
        .current_dir(root)
        .args(prefix)
        .args(args)
        .output()
        .unwrap()
}
impl Home {
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn run(&self, prefix: &[&str], args: &[&str]) -> String {
        let out = execute(self.0.path(), prefix, args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn denied(&self, prefix: &[&str], args: &[&str], reason: &str) {
        let out = execute(self.0.path(), prefix, args);
        let msg = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {msg}");
        assert!(msg.contains(reason), "{args:?}: {msg}");
    }
    fn setup() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        fs::write(home.path("plan.md"), "# Picnic\n[Photo](photo)").unwrap();
        fs::write(home.path("private.bin"), [0, 255, 12, 0, 3]).unwrap();
        home.run(OWNER, &["init", "alex"]);
        home.run(OWNER, &["enroll", "bea", "bea.key"]);
        home.run(
            OWNER,
            &["save", "note", "plan.md", "--expect", "0", "--op", "a"],
        );
        home.run(
            OWNER,
            &["save", "photo", "private.bin", "--expect", "0", "--op", "b"],
        );
        home
    }
}

#[test]
fn a_note_grant_does_not_include_its_attachment_or_history() {
    let h = Home::setup();
    assert_eq!(h.run(READER, &["list"]), "");
    h.run(OWNER, &["share", "note", "bea"]);
    assert_eq!(h.run(READER, &["list"]), "note\t1\n");
    h.run(READER, &["export", "note", "copy.md"]);
    assert_eq!(
        fs::read(h.path("copy.md")).unwrap(),
        fs::read(h.path("plan.md")).unwrap()
    );
    h.denied(READER, &["export", "photo", "leak"], "resource unavailable");
    h.denied(
        READER,
        &["export", "note", "leak", "--revision", "1"],
        "history requires owner",
    );
    h.denied(
        READER,
        &["save", "note", "plan.md", "--expect", "1", "--op", "c"],
        "owner access",
    );
    h.denied(READER, &["backup", "leak", "leak.key"], "owner access");
    h.denied(READER, &["share", "photo", "bea"], "owner access");
    h.run(OWNER, &["revoke", "note", "bea"]);
    h.denied(READER, &["export", "note", "leak"], "resource unavailable");
    assert!(!h.path("leak").exists());
    assert!(!h.path("leak.key").exists());
}

#[test]
fn lost_reply_after_another_save_returns_original_receipt() {
    let h = Home::setup();
    fs::write(h.path("later.md"), "second").unwrap();
    h.run(
        OWNER,
        &["save", "note", "later.md", "--expect", "1", "--op", "c"],
    );
    assert_eq!(
        h.run(
            OWNER,
            &["save", "note", "plan.md", "--expect", "0", "--op", "a"]
        ),
        "note revision 1\n"
    );
    h.denied(
        OWNER,
        &["save", "note", "later.md", "--expect", "0", "--op", "a"],
        "operation ID",
    );
    h.denied(
        OWNER,
        &["save", "note", "plan.md", "--expect", "1", "--op", "d"],
        "revision conflict",
    );
    assert_eq!(h.run(OWNER, &["list"]), "note\t2\nphoto\t1\n");
    h.run(OWNER, &["export", "note", "first.md", "--revision", "1"]);
    assert_eq!(
        fs::read(h.path("first.md")).unwrap(),
        fs::read(h.path("plan.md")).unwrap()
    );
}

#[test]
fn racing_writers_cannot_both_publish() {
    let h = Home::setup();
    let results = thread::scope(|scope| {
        let save = |op: &str| {
            execute(
                h.0.path(),
                OWNER,
                &["save", "note", "plan.md", "--expect", "1", "--op", op],
            )
        };
        let other = scope.spawn(move || save("left"));
        [save("right"), other.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|o| o.status.success()).count(), 1);
    assert!(
        results
            .iter()
            .any(|o| String::from_utf8_lossy(&o.stderr).contains("revision conflict"))
    );
    assert_eq!(h.run(OWNER, &["list"]), "note\t2\nphoto\t1\n");
}

#[test]
fn offline_restore_retires_all_keys_and_suspends_even_previously_active_grants() {
    let h = Home::setup();
    h.run(OWNER, &["share", "note", "bea"]);
    h.run(OWNER, &["backup", "old.hearth", "kit.key"]);
    h.run(OWNER, &["revoke", "note", "bea"]);
    fs::remove_file(h.path("home.sqlite")).unwrap();
    let dest = Home(tempfile::tempdir().unwrap());
    for file in ["old.hearth", "kit.key"] {
        fs::copy(h.path(file), dest.path(file)).unwrap();
    }
    assert_eq!(
        dest.run(&[], &["verify", "old.hearth", "kit.key"]),
        "Verified 2 revisions.\n"
    );
    dest.run(
        &[],
        &["restore", "old.hearth", "kit.key", "new.sqlite", "new.key"],
    );
    for file in ["alex.key", "bea.key"] {
        fs::copy(h.path(file), dest.path(file)).unwrap();
        dest.denied(
            &["--store", "new.sqlite", "--key", file],
            &["list"],
            "access denied",
        );
    }
    assert_eq!(dest.run(NEW, &["shares"]), "note\tbea\tsuspended\n");
    dest.denied(NEW, &["share", "note", "bea"], "inactive reader");
    dest.run(NEW, &["enroll", "bea", "fresh.key"]);
    let guest = &["--store", "new.sqlite", "--key", "fresh.key"];
    assert_eq!(dest.run(guest, &["list"]), "");
    dest.run(NEW, &["share", "note", "bea"]);
    assert_eq!(dest.run(guest, &["list"]), "note\t1\n");
    dest.run(NEW, &["export", "photo", "restored.bin"]);
    assert_eq!(
        fs::read(dest.path("restored.bin")).unwrap(),
        [0, 255, 12, 0, 3]
    );
    dest.run(guest, &["export", "note", "restored.md"]);
    assert_eq!(
        fs::read(dest.path("restored.md")).unwrap(),
        fs::read(h.path("plan.md")).unwrap()
    );
}

#[test]
fn bad_key_or_damaged_backup_never_publishes_a_store() {
    let h = Home::setup();
    h.run(OWNER, &["backup", "copy.hearth", "kit.key"]);
    let mut bytes = fs::read(h.path("copy.hearth")).unwrap();
    bytes[30] ^= 1;
    fs::write(h.path("bad.hearth"), &bytes).unwrap();
    fs::write(h.path("short.hearth"), &bytes[..25]).unwrap();
    for (archive, key) in [
        ("bad.hearth", "kit.key"),
        ("short.hearth", "kit.key"),
        ("copy.hearth", "alex.key"),
    ] {
        h.denied(
            &[],
            &["restore", archive, key, "new.sqlite", "new.key"],
            "backup authentication failed",
        );
        assert!(!h.path("new.sqlite").exists());
        assert!(!h.path("new.key").exists());
    }
    h.denied(
        &[],
        &[
            "restore",
            "copy.hearth",
            "kit.key",
            "home.sqlite",
            "new.key",
        ],
        "already exists",
    );
    assert!(!h.path("new.key").exists());
    assert_eq!(h.run(OWNER, &["list"]), "note\t1\nphoto\t1\n");
}

#[test]
fn accidental_overwrite_and_missing_store_are_refused() {
    let h = Home::setup();
    let old = fs::read(h.path("alex.key")).unwrap();
    h.denied(OWNER, &["enroll", "chris", "alex.key"], "already exists");
    h.denied(OWNER, &["export", "note", "alex.key"], "already exists");
    assert_eq!(fs::read(h.path("alex.key")).unwrap(), old);
    h.denied(
        &["--store", "missing.sqlite", "--key", "alex.key"],
        &["list"],
        "open an existing",
    );
    assert!(!h.path("missing.sqlite").exists());
    h.denied(
        OWNER,
        &[
            "save",
            "../escape",
            "plan.md",
            "--expect",
            "0",
            "--op",
            "new",
        ],
        "character ID",
    );
    fs::File::create(h.path("big"))
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    h.denied(
        OWNER,
        &["save", "note", "big", "--expect", "1", "--op", "new"],
        "input exceeds",
    );
    assert_eq!(h.run(OWNER, &["list"]), "note\t1\nphoto\t1\n");
}

#[test]
fn interrupted_transaction_never_replaces_the_prior_save() {
    // Use a child so that SQLite cannot close the connection cleanly. A tiny
    // page cache makes pages spill while the transaction is still open.
    const CHILD: &str = "HEARTH_TEST_UNCOMMITTED_WRITER";
    if std::env::var_os(CHILD).is_some() {
        let db = rusqlite::Connection::open_with_flags(
            "home.sqlite",
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .unwrap();
        db.execute_batch(
            "PRAGMA cache_size=3; BEGIN IMMEDIATE;
            INSERT INTO revisions VALUES ('note',2,zeroblob(131072),zeroblob(32),'abandoned');",
        )
        .unwrap();
        assert!(Path::new("home.sqlite-journal").is_file());
        std::process::exit(73);
    }
    let h = Home::setup();
    let status = Command::new(std::env::current_exe().unwrap())
        .current_dir(h.0.path())
        .args([
            "--exact",
            "interrupted_transaction_never_replaces_the_prior_save",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap()
        .status;
    assert_eq!(status.code(), Some(73));
    assert_eq!(h.run(OWNER, &["list"]), "note\t1\nphoto\t1\n");
    h.run(OWNER, &["export", "note", "result.md"]);
    assert_eq!(
        fs::read(h.path("result.md")).unwrap(),
        fs::read(h.path("plan.md")).unwrap()
    );
    h.run(
        OWNER,
        &[
            "save",
            "note",
            "plan.md",
            "--expect",
            "1",
            "--op",
            "abandoned",
        ],
    );
}
