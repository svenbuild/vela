// SPDX-License-Identifier: GPL-3.0-or-later

//! Ready-made home folders for the programs that draw thumbnails.
//!
//! Each run of such a program gets a new, empty home folder, so that one file cannot affect the
//! preview of another. In an empty one LibreOffice sets up a new profile, and fontconfig reads
//! every font when the system has no font cache for its version. That takes longer than the
//! preview itself. So each program does it once with a sample file from Vela, and what it made is
//! kept as a template. Every run starts with a copy of the profile and can read the font cache. No
//! run can change the template.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// A template is made again after this time. An outdated one only costs time: fontconfig reads
/// folders again that changed since.
const MAX_AGE: Duration = DAY.saturating_mul(30);
/// Other versions and what an interrupted Vela left behind go after this time. Until then another
/// running Vela may use them.
const MAX_UNUSED_AGE: Duration = DAY;
const UNFINISHED_PREFIX: &str = ".new-";
/// Parts of a template: what a home folder gets as a copy, and the font cache.
const HOME: &str = "home";
const FONT_CACHE: &str = "fontconfig";

/// Templates this process has made or tried to make, so it does so at most once.
static TRIED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
/// Templates a program has drawn a picture with.
static WORKING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn lock(paths: &'static Mutex<BTreeSet<PathBuf>>) -> MutexGuard<'static, BTreeSet<PathBuf>> {
    paths.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn templates_root() -> Option<PathBuf> {
    dirs::cache_dir().map(|cache| cache.join("vela").join("thumbnailer-homes"))
}

pub struct Template(PathBuf);

impl Template {
    /// The template of the program `name` in this `version`. When there is none, `make` sets up a
    /// home folder for one in the background, for later runs.
    pub fn find(
        root: &Path,
        name: &str,
        version: &str,
        make: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
    ) -> Option<Self> {
        let path = root.join(format!("{name}-{version}"));
        if is_younger_than(&path, MAX_AGE) {
            return Some(Self(path));
        }
        if lock(&TRIED).insert(path.clone()) {
            let (root, prefix) = (root.to_path_buf(), format!("{name}-"));
            let started = std::thread::Builder::new()
                .name("thumbnailer-home".into())
                .spawn(move || {
                    if let Err(error) = install(&root, &prefix, &path, make) {
                        log::warn!("Could not make {}: {error}", path.display());
                    }
                });
            if let Err(error) = started {
                log::warn!("Could not start making a thumbnailer home: {error}");
            }
        }
        None
    }

    /// Prepares the empty folder `home`. Returns the font cache that the program must be able to
    /// read, if the template has one. After an error `home` is empty again.
    pub fn fill(&self, home: &Path) -> io::Result<Option<PathBuf>> {
        let filled = self.copy_to(home);
        if filled.is_err() {
            empty_folder(home)?;
        }
        filled
    }

    fn copy_to(&self, home: &Path) -> io::Result<Option<PathBuf>> {
        copy_folder(&self.0.join(HOME), home)?;
        let font_cache = self.0.join(FONT_CACHE);
        if !font_cache.is_dir() {
            return Ok(None);
        }
        fs::create_dir_all(home.join(".cache"))?;
        std::os::unix::fs::symlink(&font_cache, home.join(".cache").join(FONT_CACHE))?;
        Ok(Some(font_cache))
    }

    /// Whether a failed run cannot be the fault of this template.
    pub fn is_known_to_work(&self) -> bool {
        lock(&WORKING).contains(&self.0)
    }

    pub fn mark_as_working(self) {
        lock(&WORKING).insert(self.0);
    }

    /// Removes the template, unless another run has drawn a picture with it meanwhile.
    pub fn discard(self) {
        if !self.is_known_to_work() {
            log::warn!("{} does not work and is removed", self.0.display());
            remove(&self.0);
        }
    }
}

/// Renames the folder first, so that a run that still copies it fails instead of getting a part.
fn remove(folder: &Path) {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let unused = format!("{UNFINISHED_PREFIX}{}-{name}", std::process::id());
    let unused = folder.with_file_name(unused);
    if fs::rename(folder, &unused).is_ok() {
        let _ = fs::remove_dir_all(unused);
    }
}

fn is_younger_than(path: &Path, age: Duration) -> bool {
    fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|elapsed| elapsed < age))
}

/// Makes the template and removes older ones with the same `prefix`.
fn install(
    root: &Path,
    prefix: &str,
    template: &Path,
    make: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let folder = crate::sandbox::private_folder(root, UNFINISHED_PREFIX)
        .map_err(|error| error.to_string())?;
    let home = folder.path().join(HOME);
    fs::create_dir(&home).map_err(|error| error.to_string())?;
    make(&home)?;
    finish(root, prefix, template, folder.path()).map_err(|error| error.to_string())
}

fn finish(root: &Path, prefix: &str, template: &Path, folder: &Path) -> io::Result<()> {
    let font_cache = folder.join(HOME).join(".cache").join(FONT_CACHE);
    if font_cache.is_dir() {
        fs::rename(font_cache, folder.join(FONT_CACHE))?;
    }
    // A power cut must not leave a template with empty files.
    sync_folder(folder)?;

    for entry in fs::read_dir(root)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (name.starts_with(prefix) || name.starts_with(UNFINISHED_PREFIX))
            && !is_younger_than(&entry.path(), MAX_UNUSED_AGE)
        {
            remove(&entry.path());
        }
    }
    match fs::rename(folder, template) {
        // Another Vela was faster.
        Err(_) if is_younger_than(template, MAX_AGE) => Ok(()),
        result => result,
    }
}

fn sync_folder(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_folder(&entry.path())?;
        } else {
            File::open(entry.path())?.sync_all()?;
        }
    }
    File::open(folder)?.sync_all()
}

/// Copies the files and folders in `source` into the existing folder `destination`.
fn copy_folder(source: &Path, destination: &Path) -> io::Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn empty_folder(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Instant, SystemTime};

    /// A template that is made before this returns.
    pub fn new_template(
        root: &Path,
        name: &str,
        make: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Template {
        let path = root.join(format!("{name}-1"));
        install(root, name, &path, make).unwrap();
        Template(path)
    }

    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn wait_until(condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Sets up a profile and a font cache that hold `text`.
    fn make(text: &'static str) -> impl FnOnce(&Path) -> Result<(), String> + Send {
        move |home| {
            for folder in ["profile/user", ".cache/fontconfig"] {
                fs::create_dir_all(home.join(folder)).unwrap();
                fs::write(home.join(folder).join("file"), text).unwrap();
            }
            Ok(())
        }
    }

    /// Whether `find` starts making a template. It drops the function otherwise.
    fn starts_making(root: &Path, name: &str, version: &str) -> bool {
        let (sender, receiver) = mpsc::channel();
        Template::find(root, name, version, move |_| {
            sender.send(()).unwrap();
            Err("only a test".into())
        });
        receiver.recv().is_ok()
    }

    fn set_age(path: &Path, age: Duration) {
        let file = File::open(path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
    }

    #[test]
    fn later_homes_start_with_the_template_and_cannot_change_it() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("homes");
        assert!(Template::find(&root, "pdf", "1", make("one")).is_none());
        wait_until(|| names(&root) == ["pdf-1"]);

        for _ in 0..2 {
            let template = Template::find(&root, "pdf", "1", make("two")).unwrap();
            let home = tempfile::tempdir().unwrap();
            let font_cache = template.fill(home.path()).unwrap();
            assert_eq!(font_cache, Some(root.join("pdf-1/fontconfig")));
            assert_eq!(names(home.path()), [".cache", "profile"]);
            for file in ["profile/user/file", ".cache/fontconfig/file"] {
                assert_eq!(fs::read_to_string(home.path().join(file)).unwrap(), "one");
            }
            fs::write(home.path().join("profile/user/file"), "changed by a file").unwrap();
        }
        assert_eq!(names(&root.join("pdf-1/fontconfig")), ["file"]);
    }

    #[test]
    fn a_new_template_removes_old_ones_of_its_program() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("homes");
        for name in [
            "pdf-old",
            "pdf-recent",
            "office-old",
            ".new-old",
            ".new-recent",
        ] {
            fs::create_dir_all(root.join(name).join("home")).unwrap();
        }
        for name in ["pdf-old", "office-old", ".new-old"] {
            set_age(&root.join(name), MAX_UNUSED_AGE + Duration::from_secs(1));
        }
        new_template(&root, "pdf-", make("one"));
        assert_eq!(
            names(&root),
            [".new-recent", "office-old", "pdf--1", "pdf-recent"]
        );
    }

    #[test]
    fn an_old_template_is_made_again() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("homes");
        new_template(&root, "pdf", make("one"));
        assert!(!starts_making(&root, "pdf", "1"));
        set_age(&root.join("pdf-1"), MAX_AGE + Duration::from_secs(1));
        assert!(Template::find(&root, "pdf", "1", make("two")).is_none());
        let file = root.join("pdf-1/home/profile/user/file");
        wait_until(|| fs::read_to_string(&file).is_ok_and(|text| text == "two"));
    }

    #[test]
    fn a_failed_template_leaves_nothing_and_is_not_tried_again() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("homes");
        assert!(starts_making(&root, "office", "1"));
        wait_until(|| names(&root).is_empty());
        assert!(!starts_making(&root, "office", "1"));
    }

    #[test]
    fn only_a_template_that_never_worked_is_discarded() {
        let temp = tempfile::tempdir().unwrap();
        new_template(temp.path(), "pdf", make("one")).discard();
        assert!(names(temp.path()).is_empty());
        new_template(temp.path(), "pdf", make("one")).mark_as_working();
        Template::find(temp.path(), "pdf", "1", make("two"))
            .unwrap()
            .discard();
        assert_eq!(names(temp.path()), ["pdf-1"]);
    }

    #[test]
    fn a_template_that_cannot_be_copied_leaves_the_home_empty() {
        let temp = tempfile::tempdir().unwrap();
        let template = new_template(temp.path(), "pdf", make("one"));
        let file = temp.path().join("pdf-1/home/profile/user/file");
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("missing", &file).unwrap();
        let home = tempfile::tempdir().unwrap();
        assert!(template.fill(home.path()).is_err());
        assert!(names(home.path()).is_empty());
    }
}
