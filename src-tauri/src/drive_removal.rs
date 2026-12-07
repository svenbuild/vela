// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeps drives from being unmounted or ejected while file jobs read or write them.

use crate::utils::{normalize_path, path_is_descendant_of};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

/// Error key shown when an open file, program or running job blocks unmounting or ejecting.
pub(crate) const DRIVE_BUSY: &str = "driveBusy";

const DRIVE_REMOVING: &str = "The drive is being unmounted or ejected";

#[derive(Default)]
struct State {
    next_id: u64,
    jobs: HashMap<u64, Vec<String>>,
    removing: HashMap<u64, Vec<String>>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Resolves symlinks so an alias of a folder matches the drive it is on.
fn key(path: &str) -> String {
    let path = dunce::canonicalize(path)
        .map(|path| normalize_path(&path.to_string_lossy()))
        .unwrap_or_else(|_| normalize_path(path));
    if cfg!(windows) {
        path.to_ascii_uppercase()
    } else {
        path
    }
}

fn is_on(path: &str, root: &str) -> bool {
    path == root || path_is_descendant_of(path, root)
}

/// `path` is `root` or inside it, ignoring the case of Windows paths.
pub(crate) fn is_under(path: &str, root: &str) -> bool {
    is_on(&key(path), &key(root))
}

/// A job path is on one of the drives, or holds one of them (a recursive job on a parent folder).
fn overlaps<'a>(paths: impl IntoIterator<Item = &'a String>, roots: &[String]) -> bool {
    paths.into_iter().any(|path| {
        roots
            .iter()
            .any(|root| is_on(path, root) || is_on(root, path))
    })
}

/// Paths of a running job. They stay registered until it is dropped.
pub(crate) struct JobPaths(u64);

impl JobPaths {
    /// Fails when one of the paths is on or holds a drive that is being unmounted or ejected.
    pub(crate) fn register<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let paths: Vec<String> = paths.into_iter().map(key).collect();
        let mut state = state();
        if state.removing.values().any(|roots| overlaps(&paths, roots)) {
            return Err(DRIVE_REMOVING.into());
        }
        state.next_id += 1;
        let id = state.next_id;
        state.jobs.insert(id, paths);
        Ok(Self(id))
    }
}

impl Drop for JobPaths {
    fn drop(&mut self) {
        state().jobs.remove(&self.0);
    }
}

/// Drives under removal. New jobs on them fail until it is dropped.
pub(crate) struct Removal(u64);

impl Removal {
    /// Fails with [`DRIVE_BUSY`] while a job uses a path on one of `roots` or one that holds it.
    pub(crate) fn start<'a>(roots: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let roots: Vec<String> = roots.into_iter().map(key).collect();
        let mut state = state();
        if state.jobs.values().any(|paths| overlaps(paths, &roots)) {
            return Err(DRIVE_BUSY.into());
        }
        state.next_id += 1;
        let id = state.next_id;
        state.removing.insert(id, roots);
        Ok(Self(id))
    }
}

impl Drop for Removal {
    fn drop(&mut self) {
        state().removing.remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_job_blocks_removing_its_drive_and_the_other_way_round() {
        let job = JobPaths::register(["/media/removal-test-a/photos", "/home/user"]).unwrap();
        assert_eq!(
            Removal::start(["/media/removal-test-a"]).err().as_deref(),
            Some(DRIVE_BUSY)
        );
        let other = Removal::start(["/media/removal-test-b"]).unwrap();
        assert!(JobPaths::register(["/media/removal-test-b/file"]).is_err());
        assert!(JobPaths::register(["/media/removal-test-bb/file"]).is_ok());

        drop(job);
        drop(other);

        let parent = JobPaths::register(["/media"]).unwrap();
        assert_eq!(
            Removal::start(["/media/removal-test-c"]).err().as_deref(),
            Some(DRIVE_BUSY)
        );
        let removal = Removal::start(["/media/removal-test-d/stick"]);
        drop(parent);
        assert!(removal.is_err());
        let removal = Removal::start(["/media/removal-test-d/stick"]).unwrap();
        assert!(JobPaths::register(["/media/removal-test-d"]).is_err());
        drop(removal);
        assert!(Removal::start(["/media/removal-test-a"]).is_ok());
        assert!(JobPaths::register(["/media/removal-test-b/file"]).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_job_through_a_symlink_blocks_the_drive_it_points_to() {
        let dir = tempfile::tempdir().unwrap();
        let drive = dir.path().join("drive");
        let alias = dir.path().join("alias");
        std::fs::create_dir(&drive).unwrap();
        std::os::unix::fs::symlink(&drive, &alias).unwrap();

        let _job = JobPaths::register([alias.to_str().unwrap()]).unwrap();
        assert_eq!(
            Removal::start([drive.to_str().unwrap()]).err().as_deref(),
            Some(DRIVE_BUSY)
        );
    }
}
