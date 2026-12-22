// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::{
    io::Write,
    os::unix::fs::{symlink, PermissionsExt},
    process::Command,
    time::{Duration, UNIX_EPOCH},
};

const TEST_CLAIM: &str = ".vela-trash-1234567890abcdef";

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
fn list_count_restore_and_purge_agree_on_valid_and_orphaned_items() {
    const CHILD: &str = "VELA_TRASH_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "system_integration::trash::platform::tests::list_count_restore_and_purge_agree_on_valid_and_orphaned_items"])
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

    let directories = || vec![open_fixture_trash(&root)];
    let items = || records(directories(), true);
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
    assert!(matches!(item.restore().unwrap(), Restore::Conflict(path) if path == original));
    assert_eq!(fs::read(&original).unwrap(), b"new");
    assert!(info.exists());
    fs::remove_file(&original).unwrap();
    assert!(matches!(item.restore().unwrap(), Restore::Done(warnings) if warnings.is_empty()));
    assert_eq!(fs::read(&original).unwrap(), b"old");
    assert!(!info.exists());

    let orphan_info = root.join("info/old-orphan.trashinfo");
    File::create(&orphan_info)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH))
        .unwrap();
    let ids = items().into_iter().map(|item| item.id).collect();
    let results = mutate_snapshot(ids, directories(), false);
    assert_eq!(results.len(), 3);
    assert!(results
        .iter()
        .all(|result| matches!(result, TrashMutationResult::Done { .. })));
    assert_eq!(fs::read_dir(root.join("files")).unwrap().count(), 0);
    assert!(!root.join("info/invalid.trashinfo").exists());
    assert!(orphan_info.is_file());
    assert_eq!(fs::read(&original).unwrap(), b"old");
}

#[test]
fn recovers_interrupted_claims_and_cleans_paired_staging() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Trash");
    make_trash(&root);
    let files = root.join("files");
    let claim = files.join(TEST_CLAIM);
    fs::DirBuilder::new().mode(0o700).create(&claim).unwrap();
    fs::write(claim.join("item"), "old").unwrap();
    let folder = temp.path().join("restore");
    fs::create_dir(&folder).unwrap();
    let staged = folder.join(staging_name(OsStr::new(TEST_CLAIM)));
    fs::DirBuilder::new().mode(0o700).create(&staged).unwrap();
    fs::write(staged.join("payload"), "partial").unwrap();
    fs::write(folder.join(".vela-restore-unrelated"), "keep").unwrap();
    fs::write(
        root.join("info/item.trashinfo"),
        "[Trash Info]\nPath=restore/item\n",
    )
    .unwrap();

    let mut visible = 0;
    read_payloads(&open_fixture_trash(&root), |_| visible += 1);
    assert_eq!(visible, 0);

    fs::write(files.join("item"), "new").unwrap();
    assert!(!recover_directory(&open_fixture_trash(&root)));
    assert!(!staged.exists());
    assert_eq!(fs::read(claim.join("item")).unwrap(), b"old");
    assert_eq!(fs::read(files.join("item")).unwrap(), b"new");
    assert_eq!(
        fs::read(folder.join(".vela-restore-unrelated")).unwrap(),
        b"keep"
    );

    fs::remove_file(files.join("item")).unwrap();
    assert!(recover_directory(&open_fixture_trash(&root)));
    assert_eq!(fs::read(files.join("item")).unwrap(), b"old");
    assert!(!claim.exists());
    assert!(root.join("info/item.trashinfo").exists());
}

#[test]
fn recovery_distinguishes_claims_from_orphans_with_similar_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Trash");
    make_trash(&root);
    let files = root.join("files");
    for name in [
        ".vela-trash-backup",
        ".vela-trash-not-a-valid-name",
        ".vela-trash-h9K7a2",
    ] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(files.join(name))
            .unwrap();
    }
    fs::write(files.join(".vela-trash-backup/keep"), "keep").unwrap();
    fs::write(files.join(".vela-trash-h9K7a2/interrupted"), "recover").unwrap();
    fs::write(
        root.join("info/interrupted.trashinfo"),
        "[Trash Info]\nPath=interrupted\n",
    )
    .unwrap();

    assert!(recover_directory(&open_fixture_trash(&root)));
    assert_eq!(
        fs::read(files.join(".vela-trash-backup/keep")).unwrap(),
        b"keep"
    );
    assert!(files.join(".vela-trash-not-a-valid-name").is_dir());
    assert_eq!(fs::read(files.join("interrupted")).unwrap(), b"recover");
    assert!(!files.join(".vela-trash-h9K7a2").exists());
    let items = records(vec![open_fixture_trash(&root)], true);
    assert_eq!(items.len(), 3);
}

#[test]
fn fallback_moves_each_payload_type_without_replacing_existing_items() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let target = temp.path().join("target");
    let move_with_fallback = |private_target| {
        let (file, _) = open_entry(&source).unwrap();
        rename_with_fallback(
            &source,
            &target,
            &file,
            private_target,
            Err(io::Error::from_raw_os_error(libc::EINVAL)),
        )
    };
    for mode in ["file", "symlink", "directory"] {
        match mode {
            "file" => fs::write(&source, "data").unwrap(),
            "symlink" => symlink("missing", &source).unwrap(),
            _ => {
                fs::create_dir(&source).unwrap();
                fs::write(source.join("child"), "data").unwrap();
            }
        }
        fs::create_dir(&target).unwrap();
        assert_eq!(
            move_with_fallback(false).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        fs::remove_dir(&target).unwrap();

        move_with_fallback(false).unwrap();
        assert!(source.symlink_metadata().is_err());
        match mode {
            "file" => assert_eq!(fs::read(&target).unwrap(), b"data"),
            "symlink" => assert_eq!(fs::read_link(&target).unwrap(), Path::new("missing")),
            _ => assert_eq!(fs::read(target.join("child")).unwrap(), b"data"),
        }
        fs::rename(&target, &source).unwrap();
        move_with_fallback(true).unwrap();
        assert!(source.symlink_metadata().is_err());
        remove_payload(&target, mount_of(&target)).unwrap();
    }
}

#[test]
fn home_trash_follows_its_root_symlink_even_on_an_excluded_volume() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("actual-trash");
    make_trash(&root);
    let home = temp.path().join("Trash");
    symlink(&root, &home).unwrap();
    let fixture: &[u8] = b"1 0 0:1 / / rw - nfs4 host:/home rw\n";
    let mounts = crate::dir_reader::mount::read_mounts_from(fixture).unwrap();
    assert!(!mounts[0].supports_volume_trash());
    assert!(
        open_trash_root(open_parent(&home).unwrap(), home, temp.path())
            .unwrap()
            .is_some()
    );
}

#[test]
fn restores_directory_symlink_without_following_it() {
    let temp = tempfile::tempdir().unwrap();
    let link = temp.path().join("link");
    let target = temp.path().join("target");
    let restored = temp.path().join("restored");
    fs::create_dir(&target).unwrap();
    symlink(&target, &link).unwrap();
    restore_payload(&link, &restored, mount_of(&link), OsStr::new(TEST_CLAIM)).unwrap();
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
        restore_across_filesystems(
            &source,
            &destination,
            mount_of(&source),
            OsStr::new(TEST_CLAIM)
        )
        .unwrap_err()
        .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&destination).unwrap(), b"existing");
    assert!(fs::symlink_metadata(source.join("link")).is_ok());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
    fs::remove_file(&destination).unwrap();
    restore_across_filesystems(
        &source,
        &destination,
        mount_of(&source),
        OsStr::new(TEST_CLAIM),
    )
    .unwrap();
    assert_eq!(
        fs::read_link(destination.join("link")).unwrap(),
        Path::new("missing")
    );
    assert!(!source.exists());
    assert_eq!(destination.metadata().unwrap().mode() & 0o777, 0o555);
    fs::set_permissions(destination, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn restore_falls_back_when_rename_crosses_mounts() {
    let source_dir = tempfile::tempdir().unwrap();
    let Ok(destination_dir) = tempfile::tempdir_in("/dev/shm") else {
        writeln!(
            io::stderr(),
            "EXDEV restore test skipped: /dev/shm is unavailable"
        )
        .unwrap();
        return;
    };
    if mount_of(source_dir.path()) == mount_of(destination_dir.path()) {
        writeln!(
            io::stderr(),
            "EXDEV restore test skipped: both paths use the same mount"
        )
        .unwrap();
        return;
    }
    let source = source_dir.path().join("source");
    let destination = destination_dir.path().join("destination");
    let target = source_dir.path().join("folder");
    fs::create_dir(&target).unwrap();
    symlink(&target, &source).unwrap();

    restore_payload(
        &source,
        &destination,
        mount_of(&source),
        OsStr::new(TEST_CLAIM),
    )
    .unwrap();
    assert_eq!(fs::read_link(destination).unwrap(), target);
    assert!(fs::symlink_metadata(source).is_err());
}

fn mount_of(path: &Path) -> u64 {
    mount_id(&open_entry(path).unwrap().0).unwrap()
}

fn open_fixture_trash(root: &Path) -> TrashDirectory {
    let top = root.parent().unwrap();
    let parent = open_directory(top).unwrap();
    open_trash(&parent, root.file_name().unwrap(), root.to_owned(), top)
        .unwrap()
        .unwrap()
}

#[test]
fn purge_refuses_bind_mounts_in_trash_dirs_and_payloads() {
    const CHILD: &str = "VELA_TRASH_MOUNT_TEST";
    if std::env::var_os(CHILD).is_none() {
        let run = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "true"])
            .output();
        if !run.is_ok_and(|output| output.status.success()) {
            writeln!(
                io::stderr(),
                "Trash bind mount test skipped: private mount namespace unavailable"
            )
            .unwrap();
            return;
        }
        let output = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "--propagation", "private"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "system_integration::trash::platform::tests::purge_refuses_bind_mounts_in_trash_dirs_and_payloads"])
            .env(CHILD, "1")
            .output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Trash");
    let live = temp.path().join("live");
    make_trash(&root);
    fs::create_dir(&live).unwrap();
    fs::write(live.join("keep"), "live").unwrap();

    let bind = |target: &Path| {
        assert!(Command::new("mount")
            .arg("--bind")
            .arg(&live)
            .arg(target)
            .status()
            .unwrap()
            .success());
        assert_eq!(
            live.metadata().unwrap().dev(),
            target.metadata().unwrap().dev()
        );
        assert_ne!(mount_of(&live), mount_of(target));
    };
    let unmount = |target: &Path| {
        assert!(Command::new("umount")
            .arg(target)
            .status()
            .unwrap()
            .success());
    };

    let files = root.join("files");
    bind(&files);
    let top = open_directory(temp.path()).unwrap();
    assert!(matches!(
        open_trash(&top, OsStr::new("Trash"), root.clone(), temp.path()),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV)
    ));
    unmount(&files);

    let child = files.join("folder/child");
    fs::create_dir_all(&child).unwrap();
    bind(&child);
    let mut items = records(vec![open_fixture_trash(&root)], false);
    assert!(items.pop().unwrap().purge().is_err());
    assert_eq!(fs::read(live.join("keep")).unwrap(), b"live");
    unmount(&child);

    // The same for a single file below a folder that is on the right mount.
    let file = child.join("file");
    fs::write(&file, "").unwrap();
    assert!(Command::new("mount")
        .args([
            OsStr::new("--bind"),
            live.join("keep").as_os_str(),
            file.as_os_str()
        ])
        .status()
        .unwrap()
        .success());
    let mut items = records(vec![open_fixture_trash(&root)], false);
    let error = items.pop().unwrap().purge().unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::EXDEV));
    assert_eq!(fs::read(live.join("keep")).unwrap(), b"live");
    unmount(&file);
}

#[test]
fn restore_staging_is_private_and_pinned() {
    let temp = tempfile::tempdir().unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o777)).unwrap();
    let (path, dir) = private_directory(temp.path(), ".vela-restore-").unwrap();
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o700);
    let moved = temp.path().join("moved");
    fs::rename(&path, &moved).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(fd_path(&dir).join("payload"), "staged").unwrap();
    assert_eq!(fs::read(moved.join("payload")).unwrap(), b"staged");
    assert!(!path.join("payload").exists());
}

#[test]
fn staged_restore_preserves_times_and_extended_attributes() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("file");
    let restored = temp.path().join("restored");
    let file = File::create(&source).unwrap();
    let accessed = UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    let modified = accessed + Duration::from_millis(250);
    file.set_times(
        fs::FileTimes::new()
            .set_accessed(accessed)
            .set_modified(modified),
    )
    .unwrap();
    xattr::set(&source, "user.vela-test", b"value").unwrap();

    let warnings = restore_across_filesystems(
        &source,
        &restored,
        mount_of(&source),
        OsStr::new(TEST_CLAIM),
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let metadata = restored.metadata().unwrap();
    assert_eq!(metadata.accessed().unwrap(), accessed);
    assert_eq!(metadata.modified().unwrap(), modified);
    assert_eq!(
        xattr::get(restored, "user.vela-test").unwrap().unwrap(),
        b"value"
    );
}

#[test]
fn skips_unreadable_trash_and_keeps_good_records() {
    let temp = tempfile::tempdir().unwrap();
    let good = temp.path().join("good");
    let bad = temp.path().join("bad");
    make_trash(&good);
    make_trash(&bad);
    fs::write(good.join("files/item"), "good").unwrap();
    fs::write(bad.join("files/item"), "bad").unwrap();
    let mut bad_dir = open_fixture_trash(&bad);
    if nix::unistd::Uid::effective().is_root() {
        bad_dir.files = File::open(bad.join("files/item")).unwrap();
    } else {
        fs::set_permissions(bad.join("files"), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let items = records(vec![bad_dir, open_fixture_trash(&good)], true);
    fs::set_permissions(bad.join("files"), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].directory.path, good);
}

#[test]
fn undo_preflights_all_destinations_and_reports_late_failures() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Trash");
    make_trash(&root);
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    let paths: Vec<_> = [&first, &second]
        .into_iter()
        .map(|path| path.to_str().unwrap().to_owned())
        .collect();
    for name in ["first", "second"] {
        fs::write(root.join("files").join(name), "trashed").unwrap();
        fs::write(
            root.join("info").join(info_name(OsStr::new(name))),
            format!("[Trash Info]\nPath={name}\n"),
        )
        .unwrap();
    }
    let items = || records(vec![open_fixture_trash(&root)], true);

    symlink("missing-target", &second).unwrap();
    assert!(restore_selected(paths.clone(), items()).is_err());
    assert!(!first.exists());
    fs::remove_file(&second).unwrap();

    let mut items = items();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    let results = super::super::restore_batch(paths, items, |id, item| {
        let result = restore_result(id, item.restore());
        if item.name == "first" {
            fs::write(&second, "new").unwrap();
        }
        result
    })
    .unwrap();
    assert!(matches!(results[0], TrashMutationResult::Done { .. }));
    assert!(matches!(results[1], TrashMutationResult::Conflict { .. }));
    assert_eq!(fs::read(&first).unwrap(), b"trashed");
    assert_eq!(fs::read(&second).unwrap(), b"new");
    assert!(root.join("files/second").exists());
}

#[test]
fn restore_stays_done_when_trash_information_cannot_be_removed() {
    if nix::unistd::Uid::effective().is_root() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let trash = temp.path().join("Trash");
    make_trash(&trash);
    let info = trash.join("info");
    fs::write(info.join("item.trashinfo"), "[Trash Info]\nPath=restored\n").unwrap();
    fs::write(trash.join("files/item"), "data").unwrap();
    let mut items = records(vec![open_fixture_trash(&trash)], true);
    fs::set_permissions(&info, fs::Permissions::from_mode(0o555)).unwrap();
    let result = items.pop().unwrap().restore();
    fs::set_permissions(&info, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(result.unwrap(), Restore::Done(warnings) if !warnings.is_empty()));
    assert_eq!(fs::read(temp.path().join("restored")).unwrap(), b"data");
}

#[test]
fn exclusive_rename_fails_closed_on_invalid_argument() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("keep"), "keep").unwrap();

    let error = rename_exclusive(&source, &source.join("child")).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::EINVAL));
    assert_eq!(fs::read(source.join("keep")).unwrap(), b"keep");
}

#[test]
fn a_large_trash_is_read_completely_and_in_order() {
    let temp = tempfile::tempdir().unwrap();
    let trash = temp.path().join("Trash");
    make_trash(&trash);
    for number in 0..200 {
        let name = format!("item {number}");
        fs::write(trash.join("files").join(&name), name.repeat(number)).unwrap();
        if number % 3 > 0 {
            let info = format!("[Trash Info]\nPath=folder/{number}\n");
            fs::write(trash.join(format!("info/{name}.trashinfo")), info).unwrap();
        }
    }
    let read = |directory| records(vec![directory], true);
    let items = read(open_fixture_trash(&trash));
    let listed: Vec<_> = fs::read_dir(trash.join("files"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(items.len(), 200);
    for (item, name) in items.iter().zip(listed) {
        assert_eq!(item.name, name);
        let number: usize = name.to_str().unwrap()[5..].parse().unwrap();
        assert_eq!(item.metadata.len() as usize, name.len() * number);
        let original = item.info.as_ref().map(|info| info.original_path.clone());
        let expected = temp.path().join(format!("folder/{number}"));
        assert_eq!(original, (number % 3 > 0).then_some(expected));
        assert_eq!(item.info_identity.is_some(), number % 3 > 0);
    }
}

#[test]
fn a_batch_can_purge_two_names_for_the_same_inode() {
    let temp = tempfile::tempdir().unwrap();
    let trash = temp.path().join("Trash");
    make_trash(&trash);
    let first = trash.join("files/first");
    let second = trash.join("files/second");
    fs::write(&first, "shared").unwrap();
    fs::hard_link(first, second).unwrap();

    let items = records(vec![open_fixture_trash(&trash)], false);
    assert_eq!(items.len(), 2);
    for item in items {
        item.purge().unwrap();
    }
    assert_eq!(fs::read_dir(trash.join("files")).unwrap().count(), 0);
}

#[test]
fn an_old_confirmation_cannot_purge_an_unchanged_file_trashed_again() {
    let temp = tempfile::tempdir().unwrap();
    let trash = temp.path().join("Trash");
    make_trash(&trash);
    let source = trash.join("files/item");
    let info = trash.join("info/item.trashinfo");
    let original = temp.path().join("item");
    let contents = "[Trash Info]\nPath=item\n";
    fs::write(&source, "payload").unwrap();
    fs::write(&info, contents).unwrap();
    let old_info = File::open(&info).unwrap();
    let read_item = |include_info| {
        records(vec![open_fixture_trash(&trash)], include_info)
            .pop()
            .unwrap()
    };

    let old = read_item(true);
    assert!(matches!(old.restore().unwrap(), Restore::Done(_)));
    assert!(!info.exists());
    fs::write(&info, contents).unwrap();
    File::options()
        .write(true)
        .open(&info)
        .unwrap()
        .set_times(
            fs::FileTimes::new().set_modified(old_info.metadata().unwrap().modified().unwrap()),
        )
        .unwrap();
    fs::rename(&original, &source).unwrap();

    let new = read_item(true);
    assert_eq!(file_identity(&old.metadata), file_identity(&new.metadata));
    assert_ne!(old.id, new.id);
    assert_eq!(new.id, read_item(false).id);
    assert!(old.purge().is_err());
    let results = mutate_snapshot(vec![old.id], vec![open_fixture_trash(&trash)], false);
    assert!(matches!(
        results.as_slice(),
        [TrashMutationResult::Error { .. }]
    ));
    assert_eq!(fs::read(&source).unwrap(), b"payload");
    assert_eq!(fs::read_to_string(&info).unwrap(), contents);
}

#[test]
fn stale_item_cannot_purge_a_replacement_payload() {
    let temp = tempfile::tempdir().unwrap();
    let trash = temp.path().join("Trash");
    make_trash(&trash);
    let source = trash.join("files/item");
    let original = temp.path().join("original");
    fs::write(&source, "original").unwrap();
    let item = records(vec![open_fixture_trash(&trash)], false)
        .pop()
        .unwrap();

    fs::rename(&source, &original).unwrap();
    fs::write(&source, "replacement").unwrap();

    assert!(item.purge().is_err());
    assert_eq!(fs::read(source).unwrap(), b"replacement");
    assert_eq!(fs::read(original).unwrap(), b"original");
}

#[test]
fn committed_restore_reports_source_cleanup_as_a_warning() {
    if nix::unistd::Uid::effective().is_root() {
        writeln!(
            io::stderr(),
            "Restore cleanup test skipped: root can remove the source"
        )
        .unwrap();
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().join("read-only");
    fs::create_dir(&parent).unwrap();
    let source = parent.join("source");
    let restored = temp.path().join("restored");
    fs::write(&source, "data").unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();

    let result = restore_across_filesystems(
        &source,
        &restored,
        mount_of(&source),
        OsStr::new(TEST_CLAIM),
    );

    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result
        .unwrap()
        .iter()
        .any(|warning| warning.contains("trash payload")));
    assert_eq!(fs::read(restored).unwrap(), b"data");
    assert_eq!(fs::read(source).unwrap(), b"data");
}

#[test]
fn purge_removes_read_only_directories() {
    let temp = tempfile::tempdir().unwrap();
    let trash = temp.path().join("Trash");
    make_trash(&trash);
    let folder = trash.join("files/folder");
    let nested = folder.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("item"), "trash").unwrap();
    for path in [&nested, &folder] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
    }

    let mut items = records(vec![open_fixture_trash(&trash)], false);
    items.pop().unwrap().purge().unwrap();
    assert!(!folder.exists());
}
