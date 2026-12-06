// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{linux::gvfs_share_key, NetworkWork, CONNECTION_TIMEOUT, MOUNT_CHANGED};
use crate::dir_reader::{
    drives_platform::{gvfs_network_mount_uri, linux_gvfs_root},
    mount::{linux_mount_id, read_linux_mounts},
};
use gtk::{gio, glib, prelude::*};
use std::path::Path;

pub(crate) struct GvfsMount {
    bus_name: String,
    object_path: glib::variant::ObjectPath,
    pub name: String,
    pub path: String,
}

impl GvfsMount {
    pub fn same_backend(&self, other: &Self) -> bool {
        self.bus_name == other.bus_name && self.object_path == other.object_path
    }

    pub fn id(&self, kernel_id: u64) -> String {
        format!("{kernel_id}:{}{}", self.bus_name, self.object_path.as_str())
    }

    pub fn unmount(&self) -> Result<(), String> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
            .map_err(|error| error.to_string())?;
        let source = glib::variant::ObjectPath::try_from("/").unwrap();
        bus.call_sync(
            Some(&self.bus_name),
            self.object_path.as_str(),
            "org.gtk.vfs.Mount",
            "Unmount",
            Some(&("", source, 0u32).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            CONNECTION_TIMEOUT.as_millis() as i32,
            gio::Cancellable::NONE,
        )
        .map(|_| ())
        .map_err(|error| error.to_string())
    }
}

pub(crate) fn fuse_mount_id(root: &Path) -> Option<u64> {
    let id = linux_mount_id(root)?;
    read_linux_mounts()
        .ok()?
        .iter()
        .any(|mount| mount.id == id && mount.path == root && mount.filesystem == "fuse.gvfsd-fuse")
        .then_some(id)
}

pub(crate) fn list_mounts() -> Vec<GvfsMount> {
    list_mounts_impl().unwrap_or_default()
}

fn list_mounts_impl() -> Option<Vec<GvfsMount>> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let reply = bus
        .call_sync(
            Some("org.gtk.vfs.Daemon"),
            "/org/gtk/vfs/mounttracker",
            "org.gtk.vfs.MountTracker",
            "ListMounts",
            None,
            Some(glib::VariantTy::new("(a(sossssssbay(aya{sv})ay))").unwrap()),
            gio::DBusCallFlags::NO_AUTO_START,
            1000,
            gio::Cancellable::NONE,
        )
        .ok()?;
    Some(
        reply
            .child_value(0)
            .iter()
            .filter_map(|mount| {
                // GVfs uses the daemon's unique name and object path to distinguish mounts.
                let mut path = mount.child_get::<Vec<u8>>(9);
                if path.last() == Some(&0) {
                    path.pop();
                }
                Some(GvfsMount {
                    bus_name: mount.child_get(0),
                    object_path: mount.child_get(1),
                    name: mount.child_get(3),
                    path: String::from_utf8(path).ok()?,
                })
            })
            .collect(),
    )
}

pub(crate) fn disconnect(path: &str, expected_id: Option<&str>) -> Result<(), String> {
    let root = linux_gvfs_root();
    let kernel_id = fuse_mount_id(&root).ok_or(MOUNT_CHANGED)?;
    if Path::new(path).parent() != Some(root.as_path())
        || linux_mount_id(Path::new(path)) != Some(kernel_id)
    {
        return Err(MOUNT_CHANGED.into());
    }
    let mount = list_mounts()
        .into_iter()
        .find(|mount| mount.path == path && expected_id == Some(mount.id(kernel_id).as_str()))
        .ok_or(MOUNT_CHANGED)?;
    let _work = gvfs_network_mount_uri(&mount.name)
        .and_then(|uri| gvfs_share_key(&uri))
        .map(NetworkWork::start)
        .transpose()?;
    mount.unmount()
}
