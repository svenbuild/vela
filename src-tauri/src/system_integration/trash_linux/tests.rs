// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::{
    os::unix::fs::{symlink, PermissionsExt},
    process::Command,
};

fn make_trash(root: &Path) {
    fs::create_dir_all(root.join("info")).unwrap();
    fs::create_dir_all(root.join("files")).unwrap();
}

#[test]
fn trash_rejects_symlink_directories_and_requires_sticky_shared_trash() {
    let temp = tempfile::tempdir().unwrap();
    let top = temp.path();
    let parent = open_directory(top).unwrap();
    let live = top.join("live");
    make_trash(&live);
    fs::write(live.join("files/precious"), "live").unwrap();

    let private = OsStr::new(".Trash-123");
    let root = top.join(private);
    symlink(&live, &root).unwrap();
    assert!(open_trash(&parent, private, root.clone(), top).is_err());
    fs::remove_file(&root).unwrap();
    make_trash(&root);
    fs::remove_dir(root.join("files")).unwrap();
    symlink(live.join("files"), root.join("files")).unwrap();
    assert!(open_trash(&parent, private, root.clone(), top).is_err());
    fs::remove_file(root.join("files")).unwrap();
    fs::create_dir(root.join("files")).unwrap();
    fs::remove_dir(root.join("info")).unwrap();
    symlink(live.join("info"), root.join("info")).unwrap();
    assert!(open_trash(&parent, private, root, top).is_err());

    let shared = top.join(".Trash");
    fs::create_dir(&shared).unwrap();
    assert!(shared_trash(&parent).unwrap().is_none());
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
    assert!(shared_trash(&parent).unwrap().is_some());
    fs::remove_dir(&shared).unwrap();
    symlink(&live, shared).unwrap();
    assert!(shared_trash(&parent).is_err());
    assert_eq!(fs::read(live.join("files/precious")).unwrap(), b"live");
}

#[test]
fn list_count_restore_and_empty_agree_on_valid_and_orphaned_items() {
    const CHILD: &str = "VELA_TRASH_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "system_integration::trash::platform::tests::list_count_restore_and_empty_agree_on_valid_and_orphaned_items"])
            .env(CHILD, "1")
            .env("TZ", "UTC")
            .output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed; 0 failed"),
            "{stdout}"
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let root = data.join("Trash");
    make_trash(&root);
    let info = root.join("info/a.trashinfo");
    fs::write(
        &info,
        "[Trash Info]\nPath=a%20b=1\nDeletionDate=2024-01-01T00:00:00\nPath=ignored\n",
    )
    .unwrap();
    fs::write(root.join("files/a"), "old").unwrap();
    fs::write(root.join("files/missing"), "orphan").unwrap();
    fs::write(root.join("files/invalid"), "orphan").unwrap();
    fs::write(root.join("info/invalid.trashinfo"), "Path=invalid\n").unwrap();
    symlink(data, root.join("files/link")).unwrap();

    let items = || {
        let parent = open_directory(data).unwrap();
        let directory = open_trash(&parent, OsStr::new("Trash"), root.clone(), data)
            .unwrap()
            .unwrap();
        records(vec![directory]).unwrap()
    };
    let count = items().len();
    let listed: Vec<_> = items().into_iter().map(Item::entry).collect();
    assert_eq!(count, 4);
    assert_eq!(listed.len(), count);
    for name in ["missing", "invalid", "link"] {
        assert!(listed
            .iter()
            .any(|entry| entry.name == name && entry.original_path.is_none()));
    }
    let entry = listed
        .into_iter()
        .find(|entry| entry.name == "a b=1")
        .unwrap();
    let original = entry.original_path.unwrap();
    assert_eq!(Path::new(&original), data.join("a b=1"));
    assert_eq!(entry.deletion_date, Some(1_704_067_200));
    assert_eq!(entry.size, Some(3));
    fs::write(&original, "new").unwrap();
    let item = items()
        .into_iter()
        .find(|item| item.id == entry.id)
        .unwrap();
    assert_eq!(item.restore().unwrap().as_deref(), Some(original.as_str()));
    assert_eq!(fs::read(&original).unwrap(), b"new");
    assert!(info.exists());
    fs::remove_file(&original).unwrap();
    assert!(item.restore().unwrap().is_none());
    assert_eq!(fs::read(&original).unwrap(), b"old");
    assert!(!info.exists());

    purge_items(items()).unwrap();
    assert_eq!(fs::read_dir(root.join("files")).unwrap().count(), 0);
    assert!(!root.join("info/invalid.trashinfo").exists());
    assert_eq!(fs::read(&original).unwrap(), b"old");
}

#[test]
fn restores_directory_symlink_without_following_it() {
    let temp = tempfile::tempdir().unwrap();
    let link = temp.path().join("link");
    let target = temp.path().join("target");
    let restored = temp.path().join("restored");
    fs::create_dir(&target).unwrap();
    symlink(&target, &link).unwrap();
    restore_payload(&link, &restored).unwrap();
    assert_eq!(fs::read_link(restored).unwrap(), target);
    assert!(fs::symlink_metadata(link).is_err());
}

#[test]
fn staged_restore_preserves_links_and_leaves_payload_on_conflict() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let destination = temp.path().join("destination");
    fs::create_dir(&source).unwrap();
    symlink("missing", source.join("link")).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o555)).unwrap();
    fs::write(&destination, "existing").unwrap();

    assert_eq!(
        restore_across_filesystems(&source, &destination)
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&destination).unwrap(), b"existing");
    assert!(fs::symlink_metadata(source.join("link")).is_ok());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
    fs::remove_file(&destination).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
    restore_across_filesystems(&source, &destination).unwrap();
    assert_eq!(
        fs::read_link(destination.join("link")).unwrap(),
        Path::new("missing")
    );
    assert!(!source.exists());
}

#[test]
fn restore_falls_back_when_rename_crosses_mounts() {
    let source_dir = tempfile::tempdir().unwrap();
    let Ok(destination_dir) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    if source_dir.path().metadata().unwrap().dev()
        == destination_dir.path().metadata().unwrap().dev()
    {
        return;
    }
    let source = source_dir.path().join("source");
    let destination = destination_dir.path().join("destination");
    let target = source_dir.path().join("folder");
    fs::create_dir(&target).unwrap();
    symlink(&target, &source).unwrap();

    restore_payload(&source, &destination).unwrap();
    assert_eq!(fs::read_link(destination).unwrap(), target);
    assert!(fs::symlink_metadata(source).is_err());
}
