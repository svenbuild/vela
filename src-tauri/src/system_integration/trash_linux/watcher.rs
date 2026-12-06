// SPDX-License-Identifier: GPL-3.0-or-later

use super::{home_data, mounts, open_directory, open_parent, shared_trash, user_directory};
use crate::system_integration::linux_fs::fd_path;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Seek},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const DEBOUNCE: Duration = Duration::from_millis(200);

enum Signal {
    Mounts(Vec<mounts::Mount>),
    Files(Event),
    Mutation,
}

struct ChangeSender(Sender<Signal>);

pub(in crate::system_integration::trash) fn queue_mutation(app: &AppHandle) -> bool {
    app.try_state::<ChangeSender>()
        .is_some_and(|sender| sender.0.send(Signal::Mutation).is_ok())
}

fn monitor_mounts(sender: Sender<Signal>) -> io::Result<()> {
    let mut file = File::open(mounts::MOUNT_INFO)?;
    loop {
        file.rewind()?;
        if sender
            .send(Signal::Mounts(mounts::read_from(&mut file)?))
            .is_err()
        {
            return Ok(());
        }
        let mut poll = libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLPRI,
            revents: 0,
        };
        loop {
            if unsafe { libc::poll(&mut poll, 1, -1) } >= 0 {
                break;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

#[derive(Default)]
struct Targets {
    directories: HashSet<PathBuf>,
    topology: HashSet<PathBuf>,
    contents: HashSet<PathBuf>,
}

impl Targets {
    fn contains_event(&self, path: &Path) -> bool {
        self.contents.contains(path)
            || path
                .parent()
                .is_some_and(|parent| self.contents.contains(parent))
    }

    fn add_trash(&mut self, parent: &File, root: &Path) {
        self.topology.insert(root.to_owned());
        let Ok(Some(directory)) = user_directory(&fd_path(parent).join(root.file_name().unwrap()))
        else {
            return;
        };
        self.directories.insert(root.to_owned());
        for child in ["files", "info"] {
            let path = root.join(child);
            self.topology.insert(path.clone());
            if matches!(
                user_directory(&fd_path(&directory).join(child)),
                Ok(Some(_))
            ) {
                self.contents.insert(path.clone());
                self.directories.insert(path);
            }
        }
    }
}

enum Root {
    Home(PathBuf),
    Volume(PathBuf),
}

impl Root {
    fn discover(&self) -> Targets {
        let mut targets = Targets::default();
        match self {
            Self::Home(data) => {
                targets.topology.insert(data.clone());
                for path in data.ancestors() {
                    if let Ok(metadata) = fs::metadata(path) {
                        if metadata.is_dir() {
                            targets.directories.insert(path.to_owned());
                        }
                        break;
                    }
                    targets.topology.insert(path.to_owned());
                }
                if let Ok(parent) = open_parent(data) {
                    targets.add_trash(&parent, &data.join("Trash"));
                }
            }
            Self::Volume(top) => {
                if let Ok(parent) = open_directory(top) {
                    targets.directories.insert(top.to_owned());
                    let uid = nix::unistd::Uid::current().as_raw().to_string();
                    targets.add_trash(&parent, &top.join(format!(".Trash-{uid}")));
                    let shared = top.join(".Trash");
                    targets.topology.insert(shared.clone());
                    if let Ok(Some(directory)) = shared_trash(&parent) {
                        targets.directories.insert(shared.clone());
                        targets.add_trash(&directory, &shared.join(uid));
                    }
                }
            }
        }
        targets
    }
}

#[derive(Default)]
struct WatchSet {
    discovered: HashSet<PathBuf>,
    watched: HashSet<PathBuf>,
}

impl WatchSet {
    fn sync(
        &mut self,
        paths: HashSet<PathBuf>,
        invalidated: &HashSet<PathBuf>,
        mut watch: impl FnMut(&Path, bool) -> bool,
    ) -> bool {
        let changed = paths != self.discovered;
        self.watched.retain(|path| {
            if paths.contains(path) && !invalidated.contains(path) {
                return true;
            }
            watch(path, false);
            false
        });
        for path in &paths {
            if !self.watched.contains(path) && watch(path, true) {
                self.watched.insert(path.clone());
            }
        }
        self.discovered = paths;
        changed
    }
}

#[derive(Default)]
struct Debounce(Option<Instant>);

impl Debounce {
    fn change(&mut self, now: Instant) {
        self.0 = Some(now + DEBOUNCE);
    }

    fn ready(&mut self, now: Instant) -> bool {
        if self.0.is_some_and(|deadline| now >= deadline) {
            self.0 = None;
            true
        } else {
            false
        }
    }
}

pub(in crate::system_integration::trash) fn watch(app: AppHandle) {
    let (sender, receiver) = mpsc::channel();
    let events = sender.clone();
    let mut watcher = match RecommendedWatcher::new(
        move |result: notify::Result<Event>| match result {
            Ok(event) if !matches!(event.kind, EventKind::Access(_)) => {
                let _ = events.send(Signal::Files(event));
            }
            Err(error) => log::warn!("Trash watcher: {error}"),
            _ => {}
        },
        notify::Config::default(),
    ) {
        Ok(watcher) => watcher,
        Err(error) => {
            log::warn!("Could not watch the trash: {error}");
            return;
        }
    };
    app.manage(ChangeSender(sender.clone()));
    std::thread::spawn(move || {
        if let Err(error) = monitor_mounts(sender) {
            log::warn!("Could not watch mount changes: {error}");
        }
    });

    let mut roots: Vec<(Root, Targets)> = Vec::new();
    let mut watches = WatchSet::default();
    let mut debounce = Debounce::default();
    loop {
        let signal = match debounce.0 {
            Some(deadline) => {
                receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => receiver
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        let mut invalidated = HashSet::new();
        let refresh = match signal {
            Ok(Signal::Mutation) => {
                debounce.change(Instant::now());
                false
            }
            Ok(Signal::Mounts(mounts)) => {
                invalidated.extend(watches.watched.iter().cloned());
                let home = home_data().ok().filter(|data| {
                    mounts
                        .iter()
                        .filter(|mount| data.starts_with(&mount.path))
                        .max_by_key(|mount| mount.path.as_os_str().len())
                        .is_none_or(mounts::Mount::local)
                });
                roots = mounts
                    .into_iter()
                    .filter(mounts::Mount::local)
                    .map(|mount| Root::Volume(mount.path))
                    .chain(home.map(Root::Home))
                    .map(|root| {
                        let targets = root.discover();
                        (root, targets)
                    })
                    .collect();
                debounce.change(Instant::now());
                true
            }
            Ok(Signal::Files(event)) => {
                let mut refresh = false;
                for (root, targets) in &mut roots {
                    if event.paths.iter().any(|path| targets.contains_event(path)) {
                        debounce.change(Instant::now());
                    }
                    if event.need_rescan()
                        || event
                            .paths
                            .iter()
                            .any(|path| targets.topology.contains(path))
                    {
                        invalidated.extend(
                            targets
                                .directories
                                .iter()
                                .filter(|directory| {
                                    event.need_rescan()
                                        || event
                                            .paths
                                            .iter()
                                            .any(|path| directory.starts_with(path))
                                })
                                .cloned(),
                        );
                        *targets = root.discover();
                        refresh = true;
                    }
                }
                refresh
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if debounce.ready(Instant::now()) {
                    let _ = app.emit(super::super::CHANGED, ());
                }
                false
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        if refresh {
            let paths = roots
                .iter()
                .flat_map(|(_, targets)| targets.directories.iter().cloned())
                .collect();
            let changed = watches.sync(paths, &invalidated, |path, add| {
                if add {
                    watcher.watch(path, RecursiveMode::NonRecursive).is_ok()
                } else {
                    let _ = watcher.unwatch(path);
                    false
                }
            });
            if changed {
                debounce.change(Instant::now());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_watch_does_not_change_the_discovered_set() {
        let mut watches = WatchSet::default();
        let paths = HashSet::from([PathBuf::from("/missing")]);
        assert!(watches.sync(paths.clone(), &HashSet::new(), |_, _| false));
        assert!(watches.watched.is_empty());
        assert!(!watches.sync(paths, &HashSet::new(), |_, _| true));
        assert_eq!(watches.watched.len(), 1);
    }

    #[test]
    fn a_burst_emits_once_after_the_last_change() {
        let first = Instant::now();
        let last = first + Duration::from_millis(150);
        let mut debounce = Debounce::default();
        debounce.change(first);
        debounce.change(last);
        assert!(!debounce.ready(first + DEBOUNCE));
        assert!(debounce.ready(last + DEBOUNCE));
        assert!(!debounce.ready(last + 2 * DEBOUNCE));
    }
}
