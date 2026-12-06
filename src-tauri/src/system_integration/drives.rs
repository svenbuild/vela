// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Serialize;

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveEjectCapabilities {
    ejectable: bool,
    can_power_off: bool,
}

#[cfg(target_os = "linux")]
mod linux {
    use super::DriveEjectCapabilities;
    use crate::dir_reader::mount::{read_linux_mounts, LinuxMount};
    use std::{
        collections::{HashMap, HashSet},
        os::unix::ffi::OsStrExt,
        path::Path,
        time::Duration,
    };
    use zbus::{
        blocking::{connection::Builder, Connection},
        fdo::ManagedObjects,
        zvariant::{ObjectPath, OwnedValue, Value},
    };

    const UDISKS: &str = "org.freedesktop.UDisks2";
    const ROOT: &str = "/org/freedesktop/UDisks2";
    const BLOCK: &str = "org.freedesktop.UDisks2.Block";
    const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
    const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
    const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
    const PHYSICAL_VOLUME: &str = "org.freedesktop.UDisks2.PhysicalVolume";
    const LOGICAL_VOLUME: &str = "org.freedesktop.UDisks2.LogicalVolume";

    type Properties = HashMap<String, OwnedValue>;

    fn value<'a, T: TryFrom<&'a OwnedValue>>(properties: &'a Properties, key: &str) -> Option<T> {
        properties
            .get(key)
            .and_then(|value| T::try_from(value).ok())
    }

    fn drive_path<'a>(objects: &'a ManagedObjects, device: &Path) -> Option<ObjectPath<'a>> {
        let (block_path, block) = objects.iter().find_map(|(path, object)| {
            let block = object.get(BLOCK)?;
            let raw = Vec::<u8>::try_from(block.get("Device")?.try_clone().ok()?).ok()?;
            (raw.strip_suffix(&[0]) == Some(device.as_os_str().as_bytes())).then_some((path, block))
        })?;
        if let Some(drive) =
            value::<&ObjectPath<'_>>(block, "Drive").filter(|drive| drive.as_str() != "/")
        {
            return Some(drive.clone());
        }
        let mut drives = objects.iter().filter_map(|(path, object)| {
            (object.contains_key(DRIVE) && drive_members(objects, path).contains(&&**block_path))
                .then_some(&**path)
        });
        let drive = drives.next()?;
        drives.next().is_none().then(|| drive.clone())
    }

    fn with_drive<T>(
        device: &str,
        run: impl FnOnce(
            &Connection,
            &ManagedObjects,
            &ObjectPath<'_>,
            &Properties,
        ) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let resolved =
            std::fs::canonicalize(device).map_err(|error| format!("{device}: {error}"))?;
        if !resolved.starts_with("/dev") {
            return Err(format!("{device} is not a device"));
        }

        let connection = Builder::system()
            .and_then(|builder| builder.method_timeout(Duration::from_secs(120)).build())
            .map_err(|error| format!("Could not connect to UDisks2: {error}"))?;
        let objects: ManagedObjects = connection
            .call_method(
                Some(UDISKS),
                ROOT,
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .and_then(|message| message.body().deserialize())
            .map_err(|error| format!("Could not list drives using UDisks2: {error}"))?;
        let Some(path) = drive_path(&objects, &resolved) else {
            return Ok(None);
        };
        let Some(drive) = objects.get(&path).and_then(|object| object.get(DRIVE)) else {
            return Ok(None);
        };
        run(&connection, &objects, &path, drive).map(Some)
    }

    fn capabilities(drive: &Properties) -> DriveEjectCapabilities {
        let removable = value(drive, "Removable").unwrap_or(false);
        let can_power_off = removable && value(drive, "CanPowerOff").unwrap_or(false);
        DriveEjectCapabilities {
            ejectable: can_power_off || (removable && value(drive, "Ejectable").unwrap_or(false)),
            can_power_off,
        }
    }

    pub(super) fn get_capabilities(device: &str) -> Result<DriveEjectCapabilities, String> {
        Ok(with_drive(device, |_, _, _, drive| Ok(capabilities(drive)))?.unwrap_or_default())
    }

    fn drive_members<'a>(
        objects: &'a ManagedObjects,
        drive: &ObjectPath<'_>,
    ) -> Vec<&'a ObjectPath<'static>> {
        let mut dependents = HashMap::<&ObjectPath<'_>, Vec<&ObjectPath<'static>>>::new();
        let mut physical_volumes = HashMap::<&ObjectPath<'_>, Vec<_>>::new();
        let mut roots = Vec::new();
        for (path, object) in objects {
            if let Some(block) = object.get(BLOCK) {
                if value::<&ObjectPath<'_>>(block, "Drive") == Some(drive) {
                    roots.push(&**path);
                }
                if let Some(backing) = value::<&ObjectPath<'_>>(block, "CryptoBackingDevice") {
                    dependents.entry(backing).or_default().push(path);
                }
            }
            if let Some(group) = object
                .get(PHYSICAL_VOLUME)
                .and_then(|volume| value::<&ObjectPath<'_>>(volume, "VolumeGroup"))
            {
                physical_volumes.entry(group).or_default().push(&**path);
            }
        }
        for (path, object) in objects {
            if let Some(logical) = object.get(LOGICAL_VOLUME) {
                if let Some(block) = value::<&ObjectPath<'_>>(logical, "BlockDevice")
                    .and_then(|path| objects.get_key_value(path).map(|(key, _)| &**key))
                {
                    dependents.entry(path).or_default().push(block);
                    if let Some(members) = value::<&ObjectPath<'_>>(logical, "VolumeGroup")
                        .and_then(|group| physical_volumes.get(group))
                    {
                        for member in members {
                            dependents.entry(member).or_default().push(path);
                        }
                    }
                }
            }
        }

        fn visit<'a>(
            path: &'a ObjectPath<'static>,
            dependents: &HashMap<&ObjectPath<'_>, Vec<&'a ObjectPath<'static>>>,
            seen: &mut HashSet<&'a ObjectPath<'static>>,
            order: &mut Vec<&'a ObjectPath<'static>>,
        ) {
            if seen.insert(path) {
                if let Some(children) = dependents.get(path) {
                    for child in children {
                        visit(child, dependents, seen, order);
                    }
                }
                order.push(path);
            }
        }

        let mut order = Vec::new();
        let mut seen = HashSet::new();
        for root in roots {
            visit(root, &dependents, &mut seen, &mut order);
        }
        order
    }

    fn mount_points(objects: &ManagedObjects, path: &ObjectPath<'_>) -> Vec<Vec<u8>> {
        objects
            .get(path)
            .and_then(|object| object.get(FILESYSTEM))
            .and_then(|filesystem| filesystem.get("MountPoints"))
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| Vec::<Vec<u8>>::try_from(value).ok())
            .unwrap_or_default()
    }

    fn check_power_off_siblings(
        objects: &ManagedObjects,
        path: &ObjectPath<'_>,
        drive: &Properties,
    ) -> Result<(), String> {
        let Some(sibling_id) = value::<&str>(drive, "SiblingId").filter(|id| !id.is_empty()) else {
            return Ok(());
        };
        for (other_path, object) in objects {
            let other_sibling = object
                .get(DRIVE)
                .and_then(|drive| value::<&str>(drive, "SiblingId"));
            if &**other_path != path
                && other_sibling == Some(sibling_id)
                && drive_members(objects, other_path)
                    .iter()
                    .any(|member| !mount_points(objects, member).is_empty())
            {
                return Err(
                    "Unmount the other mounted drives on this device before powering it off".into(),
                );
            }
        }
        Ok(())
    }

    fn check_volume_groups(
        objects: &ManagedObjects,
        members: &[&ObjectPath<'_>],
    ) -> Result<(), String> {
        let active_groups: HashSet<_> = members
            .iter()
            .filter_map(|member| {
                let logical = objects.get(*member)?.get(LOGICAL_VOLUME)?;
                value::<&ObjectPath<'_>>(logical, "VolumeGroup")
            })
            .collect();
        if objects.iter().any(|(member, object)| {
            !members.contains(&&**member)
                && object
                    .get(PHYSICAL_VOLUME)
                    .and_then(|volume| value::<&ObjectPath<'_>>(volume, "VolumeGroup"))
                    .is_some_and(|group| active_groups.contains(group))
        }) {
            return Err(
                "Cannot remove a drive with an active LVM volume group spanning other drives"
                    .into(),
            );
        }
        Ok(())
    }

    fn unmount_order<T>(mut mounted: Vec<(T, Vec<&Path>)>) -> Result<Vec<T>, String> {
        let mut order = Vec::new();
        while !mounted.is_empty() {
            let leaf = mounted
                .iter()
                .enumerate()
                .position(|(index, (_, paths))| {
                    !mounted
                        .iter()
                        .enumerate()
                        .any(|(other_index, (_, others))| {
                            index != other_index
                                && paths.iter().any(|parent| {
                                    others
                                        .iter()
                                        .any(|child| child != parent && child.starts_with(parent))
                                })
                        })
                })
                .ok_or("Cannot determine an unmount order for the nested filesystems")?;
            order.push(mounted.remove(leaf).0);
        }
        Ok(order)
    }

    fn check_nested_mounts(
        mounts: &[LinuxMount],
        drive_paths: &HashSet<&Path>,
    ) -> Result<(), String> {
        let drive_mounts: HashSet<_> = mounts
            .iter()
            .filter(|mount| drive_paths.contains(mount.path.as_path()))
            .map(|mount| mount.id)
            .collect();
        if drive_mounts.len() != drive_paths.len() {
            return Err(
                "Cannot verify the drive mount points. Refresh the drive list and try again."
                    .into(),
            );
        }
        for mount in mounts {
            if !drive_mounts.contains(&mount.id)
                && (drive_mounts.contains(&mount.parent_id)
                    || drive_paths.iter().any(|path| mount.path.starts_with(path)))
            {
                return Err(format!(
                    "Cannot remove the drive while {} is mounted underneath it",
                    mount.path.display()
                ));
            }
        }
        Ok(())
    }

    fn mounted_filesystems<'a>(
        objects: &ManagedObjects,
        members: &[&'a ObjectPath<'static>],
    ) -> Result<Vec<&'a ObjectPath<'static>>, String> {
        let mounted: Vec<_> = members
            .iter()
            .copied()
            .filter_map(|member| {
                let mounts = mount_points(objects, member);
                (!mounts.is_empty()).then_some((member, mounts))
            })
            .collect();
        let mut filesystems = Vec::new();
        for (member, mounts) in &mounted {
            let system = objects
                .get(*member)
                .and_then(|object| object.get(BLOCK))
                .and_then(|block| value::<bool>(block, "HintSystem"))
                .unwrap_or(false);
            let paths: Vec<_> = mounts
                .iter()
                .map(|mount| {
                    Path::new(std::ffi::OsStr::from_bytes(
                        mount.strip_suffix(&[0]).unwrap_or(mount),
                    ))
                })
                .collect();
            if system || paths.iter().any(|path| *path == Path::new("/")) {
                return Err("Cannot remove a drive with a mounted system filesystem".into());
            }
            filesystems.push((*member, paths));
        }
        if !filesystems.is_empty() {
            let paths = filesystems
                .iter()
                .flat_map(|(_, paths)| paths.iter().copied())
                .collect();
            check_nested_mounts(&read_linux_mounts()?, &paths)?;
        }
        unmount_order(filesystems)
    }

    fn deactivate_members(
        connection: &Connection,
        objects: &ManagedObjects,
        members: Vec<&ObjectPath<'static>>,
        options: &HashMap<&str, Value<'_>>,
    ) -> Result<(), String> {
        for member in members {
            let Some(object) = objects.get(member) else {
                continue;
            };
            let action = if object
                .get(ENCRYPTED)
                .and_then(|encrypted| value::<&ObjectPath<'_>>(encrypted, "CleartextDevice"))
                .is_some_and(|cleartext| cleartext.as_str() != "/")
            {
                Some((ENCRYPTED, "Lock"))
            } else if object
                .get(LOGICAL_VOLUME)
                .and_then(|logical| value::<bool>(logical, "Active"))
                .unwrap_or(false)
            {
                Some((LOGICAL_VOLUME, "Deactivate"))
            } else {
                None
            };
            if let Some((interface, operation)) = action {
                connection
                    .call_method(Some(UDISKS), member, Some(interface), operation, options)
                    .map_err(|error| format!("Could not {operation} {member}: {error}"))?;
            }
        }
        Ok(())
    }

    pub(super) fn eject(device: &str, power_off: bool) -> Result<(), String> {
        with_drive(device, |connection, objects, path, drive| {
            let capabilities = capabilities(drive);
            let method = if !power_off
                && capabilities.ejectable
                && value(drive, "Ejectable").unwrap_or(false)
            {
                "Eject"
            } else if capabilities.can_power_off {
                check_power_off_siblings(objects, path, drive)?;
                "PowerOff"
            } else {
                return Err(format!(
                    "{device} does not support the requested removal operation"
                ));
            };
            let members = drive_members(objects, path);
            check_volume_groups(objects, &members)?;
            let options = HashMap::<&str, Value<'_>>::new();
            for filesystem in mounted_filesystems(objects, &members)? {
                connection
                    .call_method(
                        Some(UDISKS),
                        filesystem,
                        Some(FILESYSTEM),
                        "Unmount",
                        &options,
                    )
                    .map_err(|error| format!("Could not unmount {filesystem}: {error}"))?;
            }
            deactivate_members(connection, objects, members, &options)?;
            connection
                .call_method(Some(UDISKS), path.clone(), Some(DRIVE), method, &options)
                .map_err(|error| format!("Could not remove {device}: {error}"))?;
            Ok(())
        })?
        .ok_or_else(|| format!("No removable drive found for {device}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn eject_preflight_rejects_foreign_and_stacked_mounts() {
            use crate::dir_reader::mount::read_mounts_from;

            let fixture = concat!(
                "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n",
                "2 1 8:2 / /media/drive rw - ext4 /dev/sdb1 rw\n",
                "3 2 8:3 / /media/drive/partition rw - ext4 /dev/sdb2 rw\n",
                "4 3 0:1 / /media/drive/partition/foreign rw - nfs4 host:/share rw\n",
                "5 2 0:2 / /media/drive rw - tmpfs tmpfs rw\n",
            )
            .as_bytes();
            let mounts = read_mounts_from(fixture).unwrap();
            let paths = HashSet::from([
                Path::new("/media/drive"),
                Path::new("/media/drive/partition"),
            ]);
            assert!(check_nested_mounts(&mounts[..3], &paths).is_ok());
            assert!(check_nested_mounts(&mounts[..4], &paths)
                .unwrap_err()
                .contains("foreign"));
            assert!(check_nested_mounts(&mounts, &paths).is_err());
        }

        #[test]
        fn unmounts_nested_filesystems_before_their_parents() {
            let order = unmount_order(vec![
                (
                    "parent",
                    vec![
                        Path::new("/media/parent"),
                        Path::new("/another/very/deep/alias"),
                    ],
                ),
                ("child", vec![Path::new("/media/parent/child")]),
                (
                    "grandchild",
                    vec![Path::new("/media/parent/child/grandchild")],
                ),
                ("sibling", vec![Path::new("/media/parent-other")]),
            ])
            .unwrap();
            assert_eq!(order, ["grandchild", "child", "parent", "sibling"]);
        }

        #[test]
        fn removable_drives_can_advertise_eject_and_power_off_independently() {
            let mut drive = Properties::from([
                ("Removable".into(), OwnedValue::from(false)),
                ("Ejectable".into(), OwnedValue::from(true)),
                ("CanPowerOff".into(), OwnedValue::from(false)),
            ]);
            assert!(!capabilities(&drive).ejectable);
            drive.insert("Removable".into(), OwnedValue::from(true));
            assert!(capabilities(&drive).ejectable);
            assert!(!capabilities(&drive).can_power_off);
            drive.insert("Ejectable".into(), OwnedValue::from(false));
            drive.insert("CanPowerOff".into(), OwnedValue::from(true));
            assert!(capabilities(&drive).ejectable);
            assert!(capabilities(&drive).can_power_off);
        }
    }
}

#[tauri::command]
pub async fn get_drive_eject_capabilities(
    device_path: String,
) -> Result<DriveEjectCapabilities, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || linux::get_capabilities(&device_path))
        .await
        .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = device_path;
        Ok(DriveEjectCapabilities::default())
    }
}

#[tauri::command]
pub async fn eject_drive(device_path: String, power_off: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || linux::eject(&device_path, power_off))
        .await
        .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (device_path, power_off);
        Err("Ejecting or powering off drives is unsupported on this platform".into())
    }
}
