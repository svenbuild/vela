// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::io::ErrorKind;

use winreg::{
    enums::{
        HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, REG_DWORD_BIG_ENDIAN, REG_EXPAND_SZ,
        REG_FULL_RESOURCE_DESCRIPTOR, REG_LINK, REG_MULTI_SZ, REG_NONE, REG_QWORD,
        REG_RESOURCE_LIST, REG_RESOURCE_REQUIREMENTS_LIST, REG_SZ,
    },
    RegKey, RegValue,
};

use crate::{RegistryKeySnapshot, RegistryValueSnapshot, ROOT_REGISTRY_KEYS};

fn value_type_name(value: &RegValue) -> String {
    match value.vtype {
        REG_NONE => "REG_NONE",
        REG_SZ => "REG_SZ",
        REG_EXPAND_SZ => "REG_EXPAND_SZ",
        REG_BINARY => "REG_BINARY",
        REG_DWORD => "REG_DWORD",
        REG_DWORD_BIG_ENDIAN => "REG_DWORD_BIG_ENDIAN",
        REG_LINK => "REG_LINK",
        REG_MULTI_SZ => "REG_MULTI_SZ",
        REG_RESOURCE_LIST => "REG_RESOURCE_LIST",
        REG_FULL_RESOURCE_DESCRIPTOR => "REG_FULL_RESOURCE_DESCRIPTOR",
        REG_RESOURCE_REQUIREMENTS_LIST => "REG_RESOURCE_REQUIREMENTS_LIST",
        REG_QWORD => "REG_QWORD",
    }
    .to_string()
}

fn value_type_from_name(value_type: &str) -> Result<winreg::enums::RegType, String> {
    match value_type {
        "REG_NONE" => Ok(REG_NONE),
        "REG_SZ" => Ok(REG_SZ),
        "REG_EXPAND_SZ" => Ok(REG_EXPAND_SZ),
        "REG_BINARY" => Ok(REG_BINARY),
        "REG_DWORD" => Ok(REG_DWORD),
        "REG_DWORD_BIG_ENDIAN" => Ok(REG_DWORD_BIG_ENDIAN),
        "REG_LINK" => Ok(REG_LINK),
        "REG_MULTI_SZ" => Ok(REG_MULTI_SZ),
        "REG_RESOURCE_LIST" => Ok(REG_RESOURCE_LIST),
        "REG_FULL_RESOURCE_DESCRIPTOR" => Ok(REG_FULL_RESOURCE_DESCRIPTOR),
        "REG_RESOURCE_REQUIREMENTS_LIST" => Ok(REG_RESOURCE_REQUIREMENTS_LIST),
        "REG_QWORD" => Ok(REG_QWORD),
        _ => Err(format!("Unsupported registry value type: {value_type}")),
    }
}

pub fn snapshot_value(name: String, value: RegValue) -> RegistryValueSnapshot {
    RegistryValueSnapshot {
        name,
        value_type: value_type_name(&value),
        bytes: value.bytes.into_owned(),
    }
}

fn snapshot_key(path: &str) -> Result<RegistryKeySnapshot, String> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match current_user.open_subkey(path) {
        Ok(key) => key,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(RegistryKeySnapshot {
                path: path.to_string(),
                existed: false,
                values: Vec::new(),
                subkeys: Vec::new(),
            });
        }
        Err(error) => return Err(format!("Failed to open registry key \"{path}\": {error}")),
    };

    let mut values = key
        .enum_values()
        .map(|value_result| {
            value_result
                .map(|(name, value)| snapshot_value(name, value))
                .map_err(|error| {
                    format!("Failed to enumerate values for registry key \"{path}\": {error}")
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut subkey_names = key
        .enum_keys()
        .map(|key_result| {
            key_result.map_err(|error| {
                format!("Failed to enumerate subkeys for registry key \"{path}\": {error}")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    values.sort_by(|left, right| left.name.cmp(&right.name));
    subkey_names.sort();

    let mut subkeys = Vec::with_capacity(subkey_names.len());
    for subkey_name in subkey_names {
        subkeys.push(snapshot_key(&format!("{path}\\{subkey_name}"))?);
    }

    Ok(RegistryKeySnapshot {
        path: path.to_string(),
        existed: true,
        values,
        subkeys,
    })
}

pub fn snapshot_registry_roots() -> Result<Vec<RegistryKeySnapshot>, String> {
    ROOT_REGISTRY_KEYS
        .iter()
        .map(|path| snapshot_key(path))
        .collect()
}

fn delete_registry_key_tree(path: &str) -> Result<(), String> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    match current_user.delete_subkey_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Failed to delete registry key \"{path}\": {error}")),
    }
}

fn restore_existing_key(snapshot: &RegistryKeySnapshot) -> Result<(), String> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = current_user
        .create_subkey(&snapshot.path)
        .map_err(|error| {
            format!(
                "Failed to create registry key \"{}\": {error}",
                snapshot.path
            )
        })?;

    for value_snapshot in &snapshot.values {
        let value = RegValue {
            bytes: value_snapshot.bytes.clone().into(),
            vtype: value_type_from_name(&value_snapshot.value_type)?,
        };
        key.set_raw_value(&value_snapshot.name, &value)
            .map_err(|error| {
                format!(
                    "Failed to restore registry value \"{}\" in \"{}\": {error}",
                    value_snapshot.name, snapshot.path
                )
            })?;
    }

    for subkey in &snapshot.subkeys {
        if subkey.existed {
            restore_existing_key(subkey)?;
        }
    }

    Ok(())
}

/// Does not check the paths: the caller only passes roots that are valid or came from
/// `snapshot_registry_roots`.
pub fn restore_registry_roots(snapshots: &[RegistryKeySnapshot]) -> Result<(), String> {
    for snapshot in snapshots {
        delete_registry_key_tree(&snapshot.path)?;
        if snapshot.existed {
            restore_existing_key(snapshot)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_type_from_name_rejects_unknown_value_type() {
        assert!(value_type_from_name("REG_NOT_A_REAL_TYPE").is_err());
    }
}
