// SPDX-License-Identifier: GPL-3.0-or-later

use super::{discover, recover_if_idle};
use crate::{
    debounce::Debounce,
    dir_reader::mount::{read_mounts_from, wait_for_mount_change, LinuxMount, MOUNT_INFO},
};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Seek},
    os::{fd::AsFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, RwLock,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

const DEBOUNCE: Duration = Duration::from_millis(200);
const MAX_DEBOUNCE: Duration = Duration::from_secs(1);
const DISCOVERY_INTERVAL: Duration = Duration::from_secs(30);

enum Signal {
    Mounts(Vec<LinuxMount>),
    Files(Event),
    Mutation,
    Stop,
}

pub(in crate::system_integration::trash) struct Watch {
    sender: Sender<Signal>,
    _mount_wake: UnixStream,
}

impl Watch {
    pub(in crate::system_integration::trash) fn start(app: AppHandle) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let (mount_stop, mount_wake) = UnixStream::pair()?;
        let events = sender.clone();
        let targets = Arc::new(RwLock::new(Targets::default()));
        let event_targets = Arc::clone(&targets);
        let watcher = RecommendedWatcher::new(
            move |result: notify::Result<Event>| match result {
                Ok(event) if event_targets.read().unwrap().accepts(&event) => {
                    let _ = events.send(Signal::Files(event));
                }
                Err(error) => log::warn!("Trash watcher: {error}"),
                _ => {}
            },
            notify::Config::default(),
        )
        .map_err(io::Error::other)?;
        let mounts = sender.clone();
        std::thread::Builder::new()
            .name("trash-watcher".into())
            .spawn(move || {
                if let Err(error) = std::thread::Builder::new()
                    .name("trash-mounts".into())
                    .spawn(move || {
                        if let Err(error) = monitor_mounts(mounts, mount_stop) {
                            log::warn!("Could not watch mount changes: {error}");
                        }
                    })
                {
                    log::warn!("Could not start trash mount watcher: {error}");
                }
                watch(app, receiver, targets, watcher);
            })?;
        Ok(Self {
            sender,
            _mount_wake: mount_wake,
        })
    }

    pub(in crate::system_integration::trash) fn notify(&self) -> bool {
        self.sender.send(Signal::Mutation).is_ok()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.sender.send(Signal::Stop);
    }
}

fn monitor_mounts(sender: Sender<Signal>, stop: UnixStream) -> io::Result<()> {
    let mut file = File::open(MOUNT_INFO)?;
    loop {
        file.rewind()?;
        if sender
            .send(Signal::Mounts(read_mounts_from(&mut file)?))
            .is_err()
        {
            return Ok(());
        }
        if wait_for_mount_change(&file, Some(stop.as_fd()), None)?.woken {
            return Ok(());
        }
    }
}

#[derive(Default)]
struct Targets {
    directories: HashSet<PathBuf>,
    identity: HashSet<(PathBuf, u64, u64)>,
    topology: HashSet<PathBuf>,
    contents: HashSet<PathBuf>,
}

impl Targets {
    fn is_content(&self, path: &Path) -> bool {
        self.contents.contains(path)
            || path
                .parent()
                .is_some_and(|parent| self.contents.contains(parent))
    }

    fn accepts(&self, event: &Event) -> bool {
        !matches!(event.kind, EventKind::Access(_))
            && (event.need_rescan()
                || event
                    .paths
                    .iter()
                    .any(|path| self.topology.contains(path) || self.is_content(path)))
    }

    fn discover(mounts: &[LinuxMount]) -> Self {
        let mut targets = Self::default();
        let discovered = discover(mounts);
        recover_if_idle(&discovered.directories);
        if let Some(data) = discovered.home {
            for path in data.ancestors() {
                targets.topology.insert(path.to_owned());
                if fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
                    targets.directories.insert(path.to_owned());
                    targets.topology.insert(data.join("Trash"));
                    break;
                }
            }
        }
        for dir in discovered.directories {
            use std::os::unix::fs::MetadataExt;
            if let Ok(meta) = dir.files.metadata() {
                targets
                    .identity
                    .insert((dir.path.clone(), dir.mount, meta.ino()));
            }
            targets.directories.insert(dir.path.clone());
            targets.topology.insert(dir.path.clone());
            let parent = dir.path.parent().unwrap();
            targets.directories.insert(parent.to_owned());
            targets.topology.insert(parent.to_owned());
            if parent != dir.top {
                targets.directories.insert(dir.top);
            }
            for (name, exists) in [("files", true), ("info", dir.info.is_some())] {
                let child = dir.path.join(name);
                targets.topology.insert(child.clone());
                if exists {
                    targets.contents.insert(child.clone());
                    targets.directories.insert(child);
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

fn watch(
    app: AppHandle,
    receiver: Receiver<Signal>,
    targets: Arc<RwLock<Targets>>,
    mut watcher: RecommendedWatcher,
) {
    let mut mounts = Vec::new();
    let mut watches = WatchSet::default();
    let mut debounce = Debounce::new(DEBOUNCE, MAX_DEBOUNCE);
    let mut next_discovery = Instant::now() + DISCOVERY_INTERVAL;
    loop {
        let deadline = debounce
            .deadline
            .map_or(next_discovery, |deadline| deadline.min(next_discovery));
        let signal = receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        if matches!(
            signal,
            Ok(Signal::Stop) | Err(mpsc::RecvTimeoutError::Disconnected)
        ) {
            return;
        }
        let now = Instant::now();
        if debounce.ready(now) {
            let _ = app.emit(super::super::CHANGED, ());
        }

        let mount_change = matches!(&signal, Ok(Signal::Mounts(_)));
        let mut invalidated = HashSet::new();
        let refresh = match signal {
            Ok(Signal::Mutation) => {
                debounce.change(now);
                false
            }
            Ok(Signal::Mounts(current)) => {
                mounts = current;
                true
            }
            Ok(Signal::Files(event)) => {
                let current = targets.read().unwrap();
                let refresh = event.need_rescan()
                    || event
                        .paths
                        .iter()
                        .any(|path| current.topology.contains(path));
                if refresh {
                    invalidated.extend(
                        watches
                            .watched
                            .iter()
                            .filter(|directory| {
                                event.need_rescan()
                                    || event.paths.iter().any(|path| directory.starts_with(path))
                            })
                            .cloned(),
                    );
                }
                if refresh || event.paths.iter().any(|path| current.is_content(path)) {
                    debounce.change(now);
                }
                refresh
            }
            Err(mpsc::RecvTimeoutError::Timeout) => false,
            Ok(Signal::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        if refresh || now >= next_discovery {
            let discovered = Targets::discover(&mounts);
            let paths = discovered.directories.clone();
            let identity_changed = {
                let mut current = targets.write().unwrap();
                let changed = discovered.identity != current.identity;
                if mount_change && changed {
                    for (path, _, _) in current.identity.difference(&discovered.identity) {
                        invalidated.extend(
                            watches
                                .watched
                                .iter()
                                .filter(|watch| watch.starts_with(path))
                                .cloned(),
                        );
                    }
                }
                *current = discovered;
                changed
            };
            if mount_change
                && !identity_changed
                && paths == watches.discovered
                && now < next_discovery
            {
                continue;
            }
            next_discovery = Instant::now() + DISCOVERY_INTERVAL;
            let changed = watches.sync(paths, &invalidated, |path, add| {
                if add {
                    watcher.watch(path, RecursiveMode::NonRecursive).is_ok()
                } else {
                    let _ = watcher.unwatch(path);
                    false
                }
            });
            if changed || identity_changed {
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
    fn unrelated_events_do_not_delay_a_pending_notification() {
        let parent = PathBuf::from("/data");
        let targets = Targets {
            directories: HashSet::from([parent.clone()]),
            topology: HashSet::from([parent.join("Trash")]),
            ..Targets::default()
        };
        let mut debounce = Debounce::new(DEBOUNCE, MAX_DEBOUNCE);
        let start = Instant::now();
        debounce.change(start);
        let noise = Event::new(EventKind::Any).add_path(parent.join("unrelated"));
        for elapsed in [DEBOUNCE / 2, DEBOUNCE] {
            assert!(!targets.accepts(&noise));
            assert_eq!(debounce.ready(start + elapsed), elapsed == DEBOUNCE);
        }
        assert!(!debounce.ready(start + 2 * DEBOUNCE));
    }

    #[test]
    fn continuous_events_are_reported_within_one_second() {
        let start = Instant::now();
        let mut debounce = Debounce::new(DEBOUNCE, MAX_DEBOUNCE);
        for elapsed in (0..1000).step_by(50) {
            let now = start + Duration::from_millis(elapsed);
            debounce.change(now);
            assert!(!debounce.ready(now));
        }
        assert!(debounce.ready(start + MAX_DEBOUNCE));
    }

    #[test]
    fn a_burst_emits_once_after_the_last_change() {
        let first = Instant::now();
        let last = first + Duration::from_millis(150);
        let mut debounce = Debounce::new(DEBOUNCE, MAX_DEBOUNCE);
        debounce.change(first);
        debounce.change(last);
        assert!(!debounce.ready(first + DEBOUNCE));
        assert!(debounce.ready(last + DEBOUNCE));
        assert!(!debounce.ready(last + 2 * DEBOUNCE));
    }
}
