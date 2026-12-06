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
    use std::{collections::HashMap, os::unix::ffi::OsStrExt, path::Path, time::Duration};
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

    type Properties = HashMap<String, OwnedValue>;

    fn value<'a, T: TryFrom<&'a OwnedValue>>(properties: &'a Properties, key: &str) -> Option<T> {
        properties
            .get(key)
            .and_then(|value| T::try_from(value).ok())
    }

    fn drive_path<'a>(objects: &'a ManagedObjects, device: &Path) -> Option<ObjectPath<'a>> {
        for object in objects.values() {
            if let Some(block) = object.get(BLOCK) {
                let raw_device = block
                    .get("Device")
                    .and_then(|value| value.try_clone().ok())
                    .and_then(|value| Vec::<u8>::try_from(value).ok());
                if raw_device
                    .as_deref()
                    .and_then(|bytes| bytes.strip_suffix(&[0]))
                    == Some(device.as_os_str().as_bytes())
                {
                    return value::<&ObjectPath<'_>>(block, "Drive").cloned();
                }
            }
        }
        None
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

    pub(super) fn eject(device: &str, power_off: bool) -> Result<(), String> {
        with_drive(device, |connection, objects, path, drive| {
            let capabilities = capabilities(drive);
            let method = if !power_off && capabilities.ejectable && value(drive, "Ejectable").unwrap_or(false) {
                "Eject"
            } else if capabilities.can_power_off {
                "PowerOff"
            } else {
                return Err(format!("{device} does not support the requested removal operation"));
            };
            let sibling_id = value::<&str>(drive, "SiblingId").filter(|id| !id.is_empty());
            let mut mounted = Vec::new();

            for (object_path, object) in objects {
                let Some(filesystem) = object.get(FILESYSTEM) else { continue };
                let Some(block) = object.get(BLOCK) else { continue };
                let mount_points = filesystem.get("MountPoints")
                    .and_then(|value| value.try_clone().ok())
                    .and_then(|value| Vec::<Vec<u8>>::try_from(value).ok())
                    .unwrap_or_default();
                if mount_points.is_empty() {
                    continue;
                }
                let Some(block_drive) = value::<&ObjectPath<'_>>(block, "Drive") else { continue };
                if block_drive == path {
                    if value(block, "HintSystem").unwrap_or(false) || mount_points.iter().any(|mount| mount == b"/\0") {
                        return Err("Cannot remove a drive with a mounted system filesystem".into());
                    }
                    mounted.push(object_path);
                } else if method == "PowerOff" && sibling_id.is_some() {
                    let sibling = objects.get(block_drive).and_then(|object| object.get(DRIVE))
                        .and_then(|drive| value::<&str>(drive, "SiblingId"));
                    if sibling == sibling_id {
                        return Err("Unmount the other mounted drives on this device before powering it off".into());
                    }
                }
            }

            let options = HashMap::<&str, Value<'_>>::new();
            for filesystem in mounted {
                connection.call_method(Some(UDISKS), filesystem, Some(FILESYSTEM), "Unmount", &options)
                    .map_err(|error| format!("Could not unmount {filesystem}: {error}"))?;
            }
            connection.call_method(Some(UDISKS), path.clone(), Some(DRIVE), method, &options)
                .map_err(|error| format!("Could not remove {device}: {error}"))?;
            Ok(())
        })?.ok_or_else(|| format!("No removable drive found for {device}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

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
