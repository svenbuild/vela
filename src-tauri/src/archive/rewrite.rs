// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Changes to an archive. Vela writes the changed archive into a temporary file next to it
//! and moves that over the original only when everything worked, so an error or a cancel
//! leaves the original untouched. Zip entries that stay are copied without compressing
//! them again; tar and 7z data is written again.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use crate::utils::{normalize_path, unique_path_where};

use super::browse::{index_of, locate, locate_selection, ArchiveIndex, Location};
use super::compress::{
    build_named_entries, sevenz_writer, tar_builder, write_entries, ArchiveBuilder,
};
use super::extract::{get_entry_path, open_archive};
use super::extract_output::{path_key, safe_entry_path};
use super::format::ArchiveFormat;
use super::jobs::{ProgressSink, ARCHIVE_ERROR_ENCRYPTED, ARCHIVE_ERROR_READ_ONLY};
use super::tar_archive::PlanKey;
use super::{sevenz_archive, tar_archive};

const ARCHIVE_CHANGED: &str = "The archive changed while Vela was writing it";

pub enum Edit {
    Delete(Vec<PathBuf>),
    Rename { from: PathBuf, to: PathBuf },
    /// Files and folders from disk, added to `folder` with "Keep both" names.
    Add { folder: PathBuf, sources: Vec<PathBuf> },
}

fn is_within(path: &Path, folder: &Path) -> bool {
    path_key(path).starts_with(path_key(folder))
}

impl Edit {
    /// Where an entry goes; `None` when it is removed.
    fn new_path(&self, path: &Path) -> Option<PathBuf> {
        match self {
            Edit::Delete(removed) => {
                (!removed.iter().any(|folder| is_within(path, folder))).then(|| path.to_path_buf())
            }
            Edit::Rename { from, to } if is_within(path, from) => {
                let rest: PathBuf = path.components().skip(from.components().count()).collect();
                // Joining an empty path would add a trailing `/` and turn a file into a folder.
                Some(if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) })
            }
            _ => Some(path.to_path_buf()),
        }
    }

    /// Fails when an entry to change is missing or a new name is taken.
    fn check(&self, index: &ArchiveIndex) -> Result<(), String> {
        let missing = |path: &PathBuf| {
            index
                .get(path)
                .is_none()
                .then(|| format!("{} is not in the archive", path.display()))
        };
        match self {
            Edit::Delete(paths) => paths.iter().find_map(missing).map_or(Ok(()), Err),
            Edit::Rename { from, to } => {
                if let Some(error) = missing(from) {
                    return Err(error);
                }
                if path_key(from) != path_key(to) && index.get(to).is_some() {
                    return Err(format!("{} already exists", to.display()));
                }
                safe_entry_path(to).map(|_| ())
            }
            Edit::Add { folder, .. } => match index.get(folder) {
                Some(entry) if !entry.is_dir => Err(format!("{} is not a folder", folder.display())),
                None if !folder.as_os_str().is_empty() => Err(format!(
                    "{} is not in the archive",
                    folder.display()
                )),
                _ => Ok(()),
            },
        }
    }
}

/// `name` as the single new name of an entry in `folder`.
pub fn renamed_path(inner: &Path, name: &str) -> Result<PathBuf, String> {
    let mut components = Path::new(name).components();
    if name.contains(['/', '\\'])
        || !matches!((components.next(), components.next()), (Some(Component::Normal(_)), None))
    {
        return Err(format!("Invalid name: {}", name));
    }
    Ok(inner.with_file_name(name))
}

/// The sources with their entry names in `folder`, "name (2).ext" when a name is taken.
fn named_sources(
    index: &ArchiveIndex,
    folder: &Path,
    sources: &[PathBuf],
) -> Result<Vec<(PathBuf, String)>, String> {
    let mut taken: HashSet<PathBuf> = index
        .children(folder)
        .map(|entry| path_key(&entry.path).into_owned())
        .collect();
    let mut named = Vec::with_capacity(sources.len());
    for source in sources {
        let source = dunce::canonicalize(source)
            .map_err(|error| format!("Failed to resolve path: {}", error))?;
        let name = source.file_name().ok_or("Invalid file name")?.to_string_lossy().to_string();
        let path = unique_path_where(&folder.join(&name), 2, &name, None, None, |candidate| {
            taken.contains(&*path_key(candidate))
        });
        taken.insert(path_key(&path).into_owned());
        named.push((source, normalize_path(&path.to_string_lossy())));
    }
    Ok(named)
}

/// One change at a time, so two changes never start from the same original.
static CHANGES: Mutex<()> = Mutex::new(());

/// Applies `edit` to the archive of `location`.
pub fn rewrite(location: &Location, edit: &Edit, sink: &ProgressSink) -> Result<(), String> {
    match location.read_only_reason() {
        Some("encrypted") => return Err(ARCHIVE_ERROR_ENCRYPTED.to_string()),
        Some(_) => return Err(ARCHIVE_ERROR_READ_ONLY.to_string()),
        None => {}
    }
    let _guard = CHANGES.lock().unwrap_or_else(|error| error.into_inner());
    let archive = dunce::canonicalize(&location.file)
        .map_err(|error| format!("Failed to resolve archive: {}", error))?;
    let before = PlanKey::of(&archive);
    let index = index_of(&archive)?;
    edit.check(&index)?;
    // Listed before the temporary file exists, so adding the archive's own folder never
    // adds the new archive to itself.
    let added = match edit {
        Edit::Add { folder, sources } => build_named_entries(&named_sources(&index, folder, sources)?)?,
        _ => Vec::new(),
    };

    let parent = archive.parent().ok_or("Invalid archive path")?;
    let temp = tempfile::Builder::new()
        .prefix(".vela-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|error| format!("Failed to create temporary file: {}", error))?;
    let file = temp
        .as_file()
        .try_clone()
        .map_err(|error| format!("Failed to create temporary file: {}", error))?;
    let new_path = |path: &Path| edit.new_path(path);

    let mut builder: Box<dyn ArchiveBuilder> = match index.format {
        ArchiveFormat::Zip => {
            let mut writer = zip::ZipWriter::new(file);
            copy_zip(&archive, &mut writer, index.encoding.as_deref(), &new_path, sink)?;
            Box::new(writer)
        }
        ArchiveFormat::SevenZip => {
            let mut writer = sevenz_writer(file)?;
            sevenz_archive::copy_into(&archive, &mut writer, &new_path, sink)?;
            Box::new(writer)
        }
        ArchiveFormat::Rar => return Err(ARCHIVE_ERROR_READ_ONLY.to_string()),
        tar_format => {
            let mut builder = tar_builder(file, tar_format)?;
            tar_archive::copy_into(&archive, tar_format, &mut builder, &new_path, sink)?;
            Box::new(builder)
        }
    };
    write_entries(builder.as_mut(), added, Some(sink))
        .and_then(|()| builder.finish())
        .map_err(|error| {
            sink.check_cancelled()
                .err()
                .unwrap_or_else(|| format!("Failed to write archive: {}", error))
        })?;
    sink.check_cancelled()?;

    if PlanKey::of(&archive) != before {
        return Err(ARCHIVE_CHANGED.to_string());
    }
    let permissions = fs::metadata(&archive)
        .map_err(|error| format!("Failed to read archive: {}", error))?
        .permissions();
    fs::set_permissions(temp.path(), permissions)
        .map_err(|error| format!("Failed to write archive: {}", error))?;
    temp.persist(&archive)
        .map_err(|error| format!("Failed to replace archive: {}", error.error))?;
    Ok(())
}

fn not_in_archive(path: &str) -> String {
    format!("Not inside an archive: {}", path)
}

/// Adds files and folders from disk to the archive folder `folder`. Returns the folder.
pub fn add(folder: &str, sources: &[String], sink: &ProgressSink) -> Result<String, String> {
    let location = locate(folder, true)?.ok_or_else(|| not_in_archive(folder))?;
    let edit = Edit::Add {
        folder: location.inner.clone(),
        sources: sources.iter().map(|path| PathBuf::from(normalize_path(path))).collect(),
    };
    rewrite(&location, &edit, sink)?;
    Ok(location.path_of(&location.inner))
}

/// Removes entries of one archive folder. Returns the folder.
pub fn delete(paths: &[String], sink: &ProgressSink) -> Result<String, String> {
    let (location, selection) = locate_selection(paths)?;
    rewrite(&location, &Edit::Delete(selection.items), sink)?;
    Ok(location.path_of(&selection.parent))
}

/// Gives the entry at `path` the name `new_name`. Returns its new path.
pub fn rename(path: &str, new_name: &str, sink: &ProgressSink) -> Result<String, String> {
    let location = locate(path, false)?.ok_or_else(|| not_in_archive(path))?;
    let to = renamed_path(&location.inner, new_name)?;
    let edit = Edit::Rename {
        from: location.inner.clone(),
        to: to.clone(),
    };
    rewrite(&location, &edit, sink)?;
    Ok(location.path_of(&to))
}

/// Adds an empty folder or file named `name` to the archive folder `folder`.
pub fn new_item(
    folder: &str,
    name: &str,
    is_directory: bool,
    sink: &ProgressSink,
) -> Result<String, String> {
    let item_path = renamed_path(Path::new("item"), name)?;
    let staging = tempfile::tempdir()
        .map_err(|error| format!("Failed to create temporary folder: {}", error))?;
    let item = staging.path().join(item_path);
    let created = if is_directory {
        fs::create_dir(&item)
    } else {
        fs::File::create(&item).map(|_| ())
    };
    created.map_err(|error| format!("Failed to create item: {}", error))?;
    add(folder, &[item.to_string_lossy().to_string()], sink)
}

/// Copies the zip entries that stay without unpacking them.
fn copy_zip(
    archive: &Path,
    writer: &mut zip::ZipWriter<fs::File>,
    encoding: Option<&str>,
    new_path: &dyn Fn(&Path) -> Option<PathBuf>,
    sink: &ProgressSink,
) -> Result<(), String> {
    let mut source = open_archive(archive)?;
    let count = source.len().max(1);
    for archive_index in 0..source.len() {
        sink.check_cancelled()?;
        let entry = source
            .by_index_raw(archive_index)
            .map_err(|error| format!("Failed to read zip entry: {}", error))?;
        let path = get_entry_path(&entry, encoding)?;
        let Some(target_path) = new_path(&path) else {
            continue;
        };
        sink.report(
            (archive_index * 100 / count) as u32,
            normalize_path(&target_path.to_string_lossy()),
        );
        let copied = if target_path == path {
            writer.raw_copy_file(entry)
        } else {
            let mut name = normalize_path(&target_path.to_string_lossy());
            if entry.is_dir() {
                name.push('/');
            }
            writer.raw_copy_file_rename(entry, name)
        };
        copied.map_err(|error| format!("Failed to write zip entry: {}", error))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::browse::read_folder;
    use super::*;
    use std::io::{Read, Write};

    fn sink() -> ProgressSink {
        ProgressSink::for_test().0
    }

    fn located(archive: &Path, inner: &str) -> Location {
        let path = format!("{}/{}", normalize_path(&archive.to_string_lossy()), inner);
        locate(path.trim_end_matches('/'), true).unwrap().unwrap()
    }

    /// Every file of the archive with its contents, folders with a `/` at the end.
    fn contents(archive: &Path) -> Vec<(String, String)> {
        let unpacked = tempfile::tempdir().unwrap();
        super::super::extract::extract_archive_to_directory_with_options(
            archive,
            unpacked.path(),
            super::super::extract::ExtractOptions {
                password: None,
                encoding: None,
                root_folder: super::super::extract::RootFolder::Keep,
                conflict_resolutions: None,
                sink: None,
            },
        )
        .unwrap();
        let mut files: Vec<(String, String)> = walkdir::WalkDir::new(unpacked.path())
            .min_depth(1)
            .into_iter()
            .flatten()
            .map(|item| {
                let relative =
                    normalize_path(&item.path().strip_prefix(unpacked.path()).unwrap().to_string_lossy());
                if item.file_type().is_dir() {
                    (format!("{}/", relative), String::new())
                } else {
                    let mut text = String::new();
                    fs::File::open(item.path()).unwrap().read_to_string(&mut text).unwrap();
                    (relative, text)
                }
            })
            .collect();
        files.sort();
        files
    }

    fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
        files.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect()
    }

    /// An archive of each writable format with `a.txt`, `docs/b.txt` and `docs/c/d.txt`.
    fn archives(folder: &Path) -> Vec<PathBuf> {
        let source = folder.join("source");
        fs::create_dir_all(source.join("docs/c")).unwrap();
        fs::write(source.join("a.txt"), "a").unwrap();
        fs::write(source.join("docs/b.txt"), "b").unwrap();
        fs::write(source.join("docs/c/d.txt"), "d").unwrap();
        [".zip", ".7z", ".tar", ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"]
            .iter()
            .map(|suffix| {
                let path = folder.join(format!("test{}", suffix));
                let format = ArchiveFormat::from_file_name(&path.to_string_lossy()).unwrap();
                super::super::compress::create_archive_from_sources_with_sink(
                    &[source.join("a.txt"), source.join("docs")],
                    &path,
                    format,
                    None,
                )
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn every_change_works_in_every_writable_format() {
        let temp = tempfile::tempdir().unwrap();
        let new_file = temp.path().join("new.txt");
        fs::write(&new_file, "new").unwrap();
        let new_folder = temp.path().join("docs");
        fs::create_dir_all(new_folder.join("inner")).unwrap();
        fs::write(new_folder.join("inner/e.txt"), "e").unwrap();

        for archive in archives(temp.path()) {
            let name = archive.display().to_string();
            let edit = Edit::Rename {
                from: PathBuf::from("docs/c"),
                to: PathBuf::from("docs/renamed"),
            };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
            assert_eq!(
                contents(&archive),
                owned(&[
                    ("a.txt", "a"),
                    ("docs/", ""),
                    ("docs/b.txt", "b"),
                    ("docs/renamed/", ""),
                    ("docs/renamed/d.txt", "d"),
                ]),
                "{name}"
            );

            let edit = Edit::Delete(vec![PathBuf::from("docs/b.txt")]);
            rewrite(&located(&archive, "docs"), &edit, &sink()).unwrap();

            let edit = Edit::Add {
                folder: PathBuf::new(),
                sources: vec![new_file.clone(), new_folder.clone(), new_file.clone()],
            };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
            assert_eq!(
                contents(&archive),
                owned(&[
                    ("a.txt", "a"),
                    ("docs (2)/", ""),
                    ("docs (2)/inner/", ""),
                    ("docs (2)/inner/e.txt", "e"),
                    ("docs/", ""),
                    ("docs/renamed/", ""),
                    ("docs/renamed/d.txt", "d"),
                    ("new (2).txt", "new"),
                    ("new.txt", "new"),
                ]),
                "{name}"
            );
            let listed = read_folder(&archive.to_string_lossy()).unwrap().unwrap();
            assert_eq!(listed.entries.len(), 5, "{name}");
        }
    }

    #[test]
    fn a_failed_or_cancelled_change_leaves_the_original_untouched() {
        let temp = tempfile::tempdir().unwrap();
        for archive in archives(temp.path()) {
            let original = fs::read(&archive).unwrap();
            let location = located(&archive, "");

            let taken = Edit::Rename {
                from: PathBuf::from("a.txt"),
                to: PathBuf::from("docs"),
            };
            assert!(rewrite(&location, &taken, &sink()).is_err());
            let missing = Edit::Delete(vec![PathBuf::from("missing.txt")]);
            assert!(rewrite(&location, &missing, &sink()).is_err());
            let unreadable = Edit::Add {
                folder: PathBuf::new(),
                sources: vec![temp.path().join("does-not-exist")],
            };
            assert!(rewrite(&location, &unreadable, &sink()).is_err());

            let (cancelled, cancel) = ProgressSink::for_test();
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            let edit = Edit::Delete(vec![PathBuf::from("a.txt")]);
            assert_eq!(
                rewrite(&location, &edit, &cancelled).unwrap_err(),
                super::super::jobs::ARCHIVE_JOB_CANCELLED
            );

            assert_eq!(fs::read(&archive).unwrap(), original, "{}", archive.display());
            let leftovers: Vec<_> = fs::read_dir(temp.path())
                .unwrap()
                .flatten()
                .filter(|item| item.file_name().to_string_lossy().starts_with(".vela-"))
                .collect();
            assert!(leftovers.is_empty());
        }
    }

    #[test]
    fn zip_entries_that_stay_are_not_compressed_again() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("raw.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer.start_file("keep.txt", stored).unwrap();
        writer.write_all(b"stored data").unwrap();
        writer.start_file("gone.txt", stored).unwrap();
        writer.write_all(b"x").unwrap();
        writer.add_directory("folder/", stored).unwrap();
        writer.finish().unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("gone.txt")]);
        rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        for (from, to) in [("keep.txt", "kept.txt"), ("folder", "renamed")] {
            let edit = Edit::Rename { from: from.into(), to: to.into() };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        }

        let mut zip = open_archive(&archive).unwrap();
        let names: Vec<String> = zip.file_names().map(|name| name.unwrap().to_string()).collect();
        assert_eq!(names, ["kept.txt", "renamed/"]);
        assert_eq!(
            zip.by_index_raw(0).unwrap().compression(),
            zip::CompressionMethod::Stored
        );
    }

    #[test]
    fn read_only_archives_are_refused() {
        use zip::unstable::write::FileOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("secret.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .with_deprecated_encryption(b"password")
            .unwrap();
        writer.start_file("secret.txt", options).unwrap();
        writer.write_all(b"hidden").unwrap();
        writer.finish().unwrap();
        let original = fs::read(&archive).unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("secret.txt")]);
        let error = rewrite(&located(&archive, ""), &edit, &sink()).unwrap_err();
        assert_eq!(error, ARCHIVE_ERROR_ENCRYPTED);
        assert_eq!(fs::read(&archive).unwrap(), original);
    }

    #[test]
    fn new_names_must_be_one_plain_name() {
        let inner = Path::new("docs/a.txt");
        assert_eq!(renamed_path(inner, "b.txt").unwrap(), Path::new("docs/b.txt"));
        for name in ["", ".", "..", "x/y", "x\\y"] {
            assert!(renamed_path(inner, name).is_err(), "{name}");
        }
    }
}
