// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(windows)]
pub(crate) use win::is_ejectable;

/// Error key shown when an open file or program blocks unmounting or ejecting.
#[cfg(any(target_os = "linux", windows))]
pub(crate) const DRIVE_BUSY: &str = "driveBusy";

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use super::DRIVE_BUSY;
    use crate::dir_reader::mount::{read_linux_mounts, LinuxMount};
    use crate::dir_reader::DriveInfo;
    use std::{
        collections::{HashMap, HashSet},
        os::unix::ffi::OsStrExt,
        path::{Path, PathBuf},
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
    const LOOP: &str = "org.freedesktop.UDisks2.Loop";
    const PARTITION: &str = "org.freedesktop.UDisks2.Partition";
    const LIST_TIMEOUT: Duration = Duration::from_secs(5);
    const EJECT_TIMEOUT: Duration = Duration::from_secs(120);

    type Properties = HashMap<String, OwnedValue>;
    type Object = HashMap<zbus::names::OwnedInterfaceName, Properties>;

    /// A filesystem that UDisks2 marks as removable (not a system device).
    pub(crate) struct Volume {
        device: PathBuf,
        name: String,
        file_system: String,
        size: u64,
        read_only: bool,
        mounted: bool,
        can_eject: bool,
    }

    impl Volume {
        pub(crate) fn device(&self) -> &Path {
            &self.device
        }

        pub(crate) fn can_eject(&self) -> bool {
            self.can_eject
        }

        pub(crate) fn unmounted_drive(&self) -> Option<DriveInfo> {
            let device_path = self.device.to_string_lossy().into_owned();
            (!self.mounted).then(|| DriveInfo {
                name: self.name.clone(),
                path: device_path.clone(),
                mount_point: String::new(),
                file_system: self.file_system.clone(),
                drive_type: "Unknown".into(),
                total_space: self.size,
                available_space: 0,
                used_space: 0,
                percent_used: 0.0,
                is_removable: true,
                is_read_only: self.read_only,
                is_mounted: false,
                device_path,
                can_disconnect: None,
                network_uri: None,
                mount_id: None,
                can_eject: self.can_eject,
            })
        }
    }

    fn device_of(block: &Properties) -> Option<PathBuf> {
        let raw = Vec::<u8>::try_from(block.get("Device")?.try_clone().ok()?).ok()?;
        let raw = raw.strip_suffix(&[0]).unwrap_or(&raw);
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(raw)))
    }

    fn connect(timeout: Duration) -> Result<(Connection, ManagedObjects), String> {
        let connection = Builder::system()
            .and_then(|builder| builder.method_timeout(timeout).build())
            .map_err(|error| format!("Could not connect to UDisks2: {error}"))?;
        let objects = connection
            .call_method(
                Some(UDISKS),
                ROOT,
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .and_then(|message| message.body().deserialize())
            .map_err(|error| format!("Could not list drives using UDisks2: {error}"))?;
        Ok((connection, objects))
    }

    /// Lists removable filesystems, mounted or not. Empty when UDisks2 is unavailable.
    pub(crate) fn volumes() -> Vec<Volume> {
        let objects = match connect(LIST_TIMEOUT) {
            Ok((_, objects)) => objects,
            Err(error) => {
                log::debug!("{error}");
                return Vec::new();
            }
        };
        let mut volumes: Vec<_> = objects
            .iter()
            .filter_map(|(path, object)| {
                let block = object.get(BLOCK)?;
                let filesystem = object.get(FILESYSTEM)?;
                // UDisks2 marks loop devices as system devices, also those the user set up.
                let own_loop = own_loop(&objects, path, object).is_some();
                if value(block, "HintIgnore").unwrap_or(true)
                    || (value(block, "HintSystem").unwrap_or(true) && !own_loop)
                    || value::<&str>(block, "IdUsage") != Some("filesystem")
                {
                    return None;
                }
                let device = device_of(block)?;
                let drive = drive_of(&objects, path, block);
                let drive_properties = drive
                    .as_ref()
                    .and_then(|drive| objects.get(drive)?.get(DRIVE));
                let can_eject = match &drive_properties {
                    Some(drive) => capabilities(drive).ejectable,
                    None => own_loop,
                };
                let name = [
                    value::<&str>(block, "HintName"),
                    value::<&str>(block, "IdLabel"),
                    drive_properties.and_then(|drive| value::<&str>(drive, "Model")),
                ]
                .into_iter()
                .flatten()
                .map(str::trim)
                .find(|name| !name.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    device
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                });
                Some(Volume {
                    name,
                    file_system: value::<&str>(block, "IdType").unwrap_or_default().into(),
                    size: value(block, "Size").unwrap_or(0),
                    read_only: value(block, "ReadOnly").unwrap_or(false),
                    mounted: filesystem
                        .get("MountPoints")
                        .and_then(|points| points.try_clone().ok())
                        .and_then(|points| Vec::<Vec<u8>>::try_from(points).ok())
                        .is_some_and(|points| !points.is_empty()),
                    can_eject,
                    device,
                })
            })
            .collect();
        // UDisks2 lists objects in no fixed order; keep the drive list stable.
        volumes.sort_by(|first, second| first.device.cmp(&second.device));
        volumes
    }

    /// The loop device behind `path` when the current user set it up.
    fn own_loop<'a>(
        objects: &'a ManagedObjects,
        path: &'a ObjectPath<'_>,
        object: &'a Object,
    ) -> Option<&'a ObjectPath<'static>> {
        let loop_path = match object.get(PARTITION) {
            Some(partition) => value::<&ObjectPath<'_>>(partition, "Table")?,
            None => path,
        };
        let (loop_path, loop_object) = objects.get_key_value(loop_path)?;
        let owner = value::<u32>(loop_object.get(LOOP)?, "SetupByUID")?;
        (owner == unsafe { libc::getuid() }).then_some(&**loop_path)
    }

    fn value<'a, T: TryFrom<&'a OwnedValue>>(properties: &'a Properties, key: &str) -> Option<T> {
        properties
            .get(key)
            .and_then(|value| T::try_from(value).ok())
    }

    fn drive_of(
        objects: &ManagedObjects,
        block_path: &ObjectPath<'_>,
        block: &Properties,
    ) -> Option<ObjectPath<'static>> {
        if let Some(drive) =
            value::<&ObjectPath<'_>>(block, "Drive").filter(|drive| drive.as_str() != "/")
        {
            return Some(drive.to_owned());
        }
        let mut drives = objects.iter().filter_map(|(path, object)| {
            (object.contains_key(DRIVE) && drive_members(objects, path).contains(&block_path))
                .then_some(&**path)
        });
        let drive = drives.next()?;
        drives.next().is_none().then(|| drive.to_owned())
    }

    struct Capabilities {
        ejectable: bool,
        can_power_off: bool,
    }

    fn capabilities(drive: &Properties) -> Capabilities {
        let removable = value(drive, "Removable").unwrap_or(false);
        let can_power_off = removable && value(drive, "CanPowerOff").unwrap_or(false);
        Capabilities {
            ejectable: can_power_off || (removable && value(drive, "Ejectable").unwrap_or(false)),
            can_power_off,
        }
    }

    fn drive_members<'a>(
        objects: &'a ManagedObjects,
        drive: &ObjectPath<'_>,
    ) -> Vec<&'a ObjectPath<'static>> {
        members(objects, |_, object| {
            object
                .get(BLOCK)
                .and_then(|block| value::<&ObjectPath<'_>>(block, "Drive"))
                == Some(drive)
        })
    }

    /// The loop device and its partitions, with everything stacked on them.
    fn loop_members<'a>(
        objects: &'a ManagedObjects,
        loop_path: &ObjectPath<'_>,
    ) -> Vec<&'a ObjectPath<'static>> {
        members(objects, |path, object| {
            path == loop_path
                || object
                    .get(PARTITION)
                    .and_then(|partition| value::<&ObjectPath<'_>>(partition, "Table"))
                    == Some(loop_path)
        })
    }

    /// The blocks that `is_root` selects and the devices stacked on them, upper layers first.
    fn members<'a>(
        objects: &'a ManagedObjects,
        is_root: impl Fn(&ObjectPath<'_>, &Object) -> bool,
    ) -> Vec<&'a ObjectPath<'static>> {
        let mut dependents = HashMap::<&ObjectPath<'_>, Vec<&ObjectPath<'static>>>::new();
        let mut physical_volumes = HashMap::<&ObjectPath<'_>, Vec<_>>::new();
        let mut roots = Vec::new();
        for (path, object) in objects {
            if let Some(block) = object.get(BLOCK) {
                if is_root(path, object) {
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

    /// `user_loop`: UDisks2 marks every loop device as a system device, so skip that hint.
    fn mounted_filesystems<'a>(
        objects: &ManagedObjects,
        members: &[&'a ObjectPath<'static>],
        user_loop: bool,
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
            let system = !user_loop
                && objects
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

    fn call_error(error: zbus::Error, describe: impl FnOnce(zbus::Error) -> String) -> String {
        match &error {
            zbus::Error::MethodError(name, _, _)
                if name.as_str() == "org.freedesktop.UDisks2.Error.DeviceBusy" =>
            {
                DRIVE_BUSY.into()
            }
            _ => describe(error),
        }
    }

    /// Unmounts every filesystem of the drive or loop device behind `device`, then powers
    /// the drive off (or ejects its media when it cannot power off) or detaches the loop device.
    pub(super) fn eject(device: &str) -> Result<(), String> {
        let resolved =
            std::fs::canonicalize(device).map_err(|error| format!("{device}: {error}"))?;
        if !resolved.starts_with("/dev") {
            return Err(format!("{device} is not a device"));
        }
        let (connection, objects) = connect(EJECT_TIMEOUT)?;
        let not_removable = || format!("No removable drive found for {device}");
        let (block_path, object) = objects
            .iter()
            .find(|(_, object)| {
                object
                    .get(BLOCK)
                    .and_then(device_of)
                    .is_some_and(|path| path == resolved)
            })
            .ok_or_else(not_removable)?;
        let block = &object[BLOCK];
        let (target, interface, method, members, user_loop) =
            if let Some(path) = drive_of(&objects, block_path, block) {
                let drive = objects
                    .get(&path)
                    .and_then(|object| object.get(DRIVE))
                    .ok_or_else(not_removable)?;
                let capabilities = capabilities(drive);
                let method = if capabilities.can_power_off {
                    check_power_off_siblings(&objects, &path, drive)?;
                    "PowerOff"
                } else if capabilities.ejectable {
                    "Eject"
                } else {
                    return Err(not_removable());
                };
                let members = drive_members(&objects, &path);
                (path, DRIVE, method, members, false)
            } else if let Some(path) = own_loop(&objects, block_path, object) {
                (
                    path.to_owned(),
                    LOOP,
                    "Delete",
                    loop_members(&objects, path),
                    true,
                )
            } else {
                return Err(not_removable());
            };
        check_volume_groups(&objects, &members)?;
        let options = HashMap::<&str, Value<'_>>::new();
        for filesystem in mounted_filesystems(&objects, &members, user_loop)? {
            connection
                .call_method(
                    Some(UDISKS),
                    filesystem,
                    Some(FILESYSTEM),
                    "Unmount",
                    &options,
                )
                .map_err(|error| {
                    call_error(error, |error| {
                        format!("Could not unmount {filesystem}: {error}")
                    })
                })?;
        }
        deactivate_members(&connection, &objects, members, &options)?;
        connection
            .call_method(Some(UDISKS), &target, Some(interface), method, &options)
            .map_err(|error| {
                call_error(error, |error| format!("Could not remove {device}: {error}"))
            })?;
        Ok(())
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

#[cfg(windows)]
mod win {
    use super::DRIVE_BUSY;
    use std::mem::size_of;
    use windows::{
        core::PCWSTR,
        Win32::{
            Devices::DeviceAndDriverInstallation::{
                CM_Get_DevNode_Registry_PropertyW, CM_Get_Parent, CM_Request_Device_EjectW,
                PNP_VetoDevice, PNP_VetoOutstandingOpen, PNP_VetoPendingClose, PNP_VetoTypeUnknown,
                PNP_VetoWindowsApp, PNP_VetoWindowsService, SetupDiDestroyDeviceInfoList,
                SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
                SetupDiGetDeviceInterfaceDetailW, CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES,
                CONFIGRET, CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO,
                PNP_VETO_TYPE, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
                SP_DEVINFO_DATA,
            },
            Foundation::{CloseHandle, HANDLE},
            Storage::FileSystem::{
                BusType1394, BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, GetDriveTypeW,
                FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            },
            System::{
                Ioctl::{
                    PropertyStandardQuery, StorageDeviceProperty, GUID_DEVINTERFACE_DISK,
                    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
                    STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
                },
                WindowsProgramming::DRIVE_REMOVABLE,
                IO::DeviceIoControl,
            },
        },
    };

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    struct DeviceList(HDEVINFO);

    impl Drop for DeviceList {
        fn drop(&mut self) {
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Opens a device for IOCTLs only, so it needs no rights and blocks nothing.
    fn open(path: PCWSTR) -> windows::core::Result<Handle> {
        unsafe {
            CreateFileW(
                path,
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .map(Handle)
    }

    fn ioctl<T: Default>(
        device: &Handle,
        code: u32,
        input: Option<&STORAGE_PROPERTY_QUERY>,
    ) -> Option<T> {
        let mut output = T::default();
        let (input, input_size) = input.map_or((None, 0), |query| {
            (
                Some(query as *const STORAGE_PROPERTY_QUERY as *const _),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            )
        });
        unsafe {
            DeviceIoControl(
                device.0,
                code,
                input,
                input_size,
                Some(&mut output as *mut T as *mut _),
                size_of::<T>() as u32,
                None,
                None,
            )
        }
        .ok()
        .map(|_| output)
    }

    fn drive_letter(mount_point: &str) -> Option<char> {
        let trimmed = mount_point.trim().trim_end_matches(['\\', '/']);
        let mut characters = trimmed.chars();
        let letter = characters.next().filter(char::is_ascii_alphabetic)?;
        (characters.next() == Some(':') && characters.next().is_none())
            .then(|| letter.to_ascii_uppercase())
    }

    fn open_volume(letter: char) -> windows::core::Result<Handle> {
        open(PCWSTR(wide(&format!(r"\\.\{letter}:")).as_ptr()))
    }

    /// Removable drives and disks on USB, SD, MMC or FireWire, like the Explorer's Eject.
    pub(crate) fn is_ejectable(mount_point: &str) -> bool {
        let Some(letter) = drive_letter(mount_point) else {
            return false;
        };
        let root = wide(&format!("{letter}:\\"));
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == DRIVE_REMOVABLE {
            return true;
        }
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        open_volume(letter)
            .ok()
            .and_then(|volume| {
                ioctl::<STORAGE_DEVICE_DESCRIPTOR>(
                    &volume,
                    IOCTL_STORAGE_QUERY_PROPERTY,
                    Some(&query),
                )
            })
            .is_some_and(|descriptor| {
                [BusTypeUsb, BusTypeSd, BusTypeMmc, BusType1394].contains(&descriptor.BusType)
            })
    }

    /// The device node of the disk with this number.
    fn disk_node(number: u32) -> Result<u32, String> {
        let list = unsafe {
            SetupDiGetClassDevsW(
                Some(&GUID_DEVINTERFACE_DISK),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        }
        .map(DeviceList)
        .map_err(|error| error.message())?;
        for index in 0.. {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if unsafe {
                SetupDiEnumDeviceInterfaces(
                    list.0,
                    None,
                    &GUID_DEVINTERFACE_DISK,
                    index,
                    &mut interface,
                )
            }
            .is_err()
            {
                break;
            }
            let mut size = 0;
            let _ = unsafe {
                SetupDiGetDeviceInterfaceDetailW(list.0, &interface, None, 0, Some(&mut size), None)
            };
            // u64 keeps the detail struct aligned.
            let mut buffer = vec![0u64; (size as usize).div_ceil(8).max(1)];
            let detail = buffer
                .as_mut_ptr()
                .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
            let mut info = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    list.0,
                    &interface,
                    Some(detail),
                    size,
                    None,
                    Some(&mut info),
                )
            }
            .is_err()
            {
                continue;
            }
            let path = PCWSTR(unsafe { std::ptr::addr_of!((*detail).DevicePath) }.cast());
            let matches = open(path).ok().and_then(|disk| {
                ioctl::<STORAGE_DEVICE_NUMBER>(&disk, IOCTL_STORAGE_GET_DEVICE_NUMBER, None)
            });
            if matches.is_some_and(|disk| disk.DeviceNumber == number) {
                return Ok(info.DevInst);
            }
        }
        Err("Could not find the disk of this drive".into())
    }

    fn is_removable_node(node: u32) -> bool {
        let mut capabilities = 0u32;
        let mut size = size_of::<u32>() as u32;
        let status = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                node,
                CM_DRP_CAPABILITIES,
                None,
                Some(&mut capabilities as *mut u32 as *mut _),
                &mut size,
                0,
            )
        };
        status == CR_SUCCESS && capabilities & CM_DEVCAP_REMOVABLE.0 != 0
    }

    /// Asks Plug and Play to remove the device that holds the drive, like the Explorer's Eject.
    pub(super) fn eject(mount_point: &str) -> Result<(), String> {
        let letter = drive_letter(mount_point)
            .filter(|_| is_ejectable(mount_point))
            .ok_or_else(|| format!("{mount_point} cannot be ejected"))?;
        let number = open_volume(letter)
            .ok()
            .and_then(|volume| {
                ioctl::<STORAGE_DEVICE_NUMBER>(&volume, IOCTL_STORAGE_GET_DEVICE_NUMBER, None)
            })
            .ok_or_else(|| format!("Could not find the disk of {letter}:"))?
            .DeviceNumber;
        let mut node = disk_node(number)?;
        while !is_removable_node(node) {
            let mut parent = 0;
            if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
                return Err(format!("{letter}: cannot be ejected"));
            }
            node = parent;
        }
        let (result, veto) =
            crate::dir_watcher::without_watchers_under(&format!("{letter}:/"), || {
                request_eject(node)
            });
        match veto {
            PNP_VetoTypeUnknown if result == CR_SUCCESS => Ok(()),
            veto if BUSY_VETOES.contains(&veto) => Err(DRIVE_BUSY.into()),
            PNP_VETO_TYPE(veto) => Err(format!(
                "Windows could not eject {letter}: (error {}, veto {veto})",
                result.0
            )),
        }
    }

    /// Open files on the volume show up as a veto by the volume device.
    const BUSY_VETOES: [PNP_VETO_TYPE; 5] = [
        PNP_VetoOutstandingOpen,
        PNP_VetoPendingClose,
        PNP_VetoWindowsApp,
        PNP_VetoWindowsService,
        PNP_VetoDevice,
    ];

    fn request_eject(node: u32) -> (CONFIGRET, PNP_VETO_TYPE) {
        let mut attempt = 1;
        loop {
            let mut veto = PNP_VetoTypeUnknown;
            let mut veto_name = [0u16; 260];
            // A veto name buffer keeps Windows from showing its own message.
            let result =
                unsafe { CM_Request_Device_EjectW(node, Some(&mut veto), Some(&mut veto_name), 0) };
            // Folder watchers let go of the drive in the background, so busy gets a few tries.
            if result == CR_SUCCESS || !BUSY_VETOES.contains(&veto) || attempt == 4 {
                return (result, veto);
            }
            attempt += 1;
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
}

/// Removable filesystems that are not mounted. Windows mounts them on its own.
#[tauri::command]
pub async fn get_unmounted_drives() -> Result<Vec<crate::dir_reader::DriveInfo>, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(|| {
        linux::volumes()
            .iter()
            .filter_map(linux::Volume::unmounted_drive)
            .collect()
    })
    .await
    .map_err(|error| error.to_string());
    #[cfg(not(target_os = "linux"))]
    Ok(Vec::new())
}

/// Prepares the drive behind `device_path` (Linux) or `mount_point` (Windows) for removal.
#[tauri::command]
pub async fn eject_drive(device_path: String, mount_point: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let eject = move || {
        let _ = mount_point;
        linux::eject(&device_path)
    };
    #[cfg(windows)]
    let eject = move || {
        let _ = device_path;
        win::eject(&mount_point)
    };
    #[cfg(any(target_os = "linux", windows))]
    return tauri::async_runtime::spawn_blocking(eject)
        .await
        .map_err(|error| error.to_string())?;
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (device_path, mount_point);
        Err("Ejecting drives is unsupported on this platform".into())
    }
}
