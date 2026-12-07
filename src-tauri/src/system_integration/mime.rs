// SPDX-License-Identifier: GPL-3.0-or-later

use crate::process_runner::run_command_captured;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub(super) const DIRECTORY_MIME: &str = "inode/directory";

/// Error code the frontend shows as a translated message.
pub(crate) const MIMEAPPS_SYMLINK_ERROR: &str = "mimeapps-list-is-symlink";

pub(crate) fn mimeapps_path() -> Result<PathBuf, String> {
    dirs::config_dir()
        .map(|dir| dir.join("mimeapps.list"))
        .ok_or_else(|| "Could not locate the configuration directory".into())
}

/// Tools like home-manager link this file; writing it would replace their link.
pub(crate) fn ensure_mimeapps_writable(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(MIMEAPPS_SYMLINK_ERROR.into()),
        _ => Ok(()),
    }
}

fn xdg_mime(args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("xdg-mime");
    command.args(args);
    let output = run_command_captured(command, None, Duration::from_secs(10))
        .map_err(|error| error.describe("xdg-mime"))?;
    if output.is_success() {
        Ok(output.stdout.trim().into())
    } else {
        Err(format!("xdg-mime: {}", output.error_text()))
    }
}

pub(crate) fn query_default(mime_type: &str) -> Result<Option<String>, String> {
    let handler = xdg_mime(&["query", "default", mime_type])?;
    Ok((!handler.is_empty()).then_some(handler))
}

pub(crate) fn set_default(desktop_id: &str, mime_type: &str) -> Result<(), String> {
    validate_association(desktop_id, mime_type)?;
    if crate::open_with::find_linux_desktop_file(desktop_id).is_none() {
        return Err(format!("Desktop entry {desktop_id} is not installed"));
    }
    ensure_mimeapps_writable(&mimeapps_path()?)?;
    xdg_mime(&["default", desktop_id, mime_type])?;
    if query_default(mime_type)?.as_deref() != Some(desktop_id) {
        return Err(format!(
            "{desktop_id} did not become the default for {mime_type}"
        ));
    }
    Ok(())
}

fn validate_association(desktop_id: &str, mime_type: &str) -> Result<(), String> {
    if desktop_id.starts_with('-')
        || !desktop_id
            .strip_suffix(".desktop")
            .is_some_and(|name| !name.is_empty())
        || !desktop_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-+@".contains(&byte))
    {
        return Err("Expected an installed desktop file ID".into());
    }
    let valid_token = |token: &str| {
        !token.is_empty()
            && token.as_bytes()[0].is_ascii_alphanumeric()
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&byte))
    };
    if !mime_type
        .split_once('/')
        .is_some_and(|(kind, subtype)| valid_token(kind) && valid_token(subtype))
    {
        return Err("Expected a MIME type such as text/plain".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_association_accepts_desktop_ids_and_rejects_paths_and_invalid_mime_types() {
        assert!(validate_association(super::super::VELA_DESKTOP.0, DIRECTORY_MIME).is_ok());
        assert!(validate_association("image-viewer.desktop", "image/svg+xml").is_ok());
        assert!(validate_association("../viewer.desktop", "text/plain").is_err());
        assert!(validate_association("-viewer.desktop", "text/plain").is_err());
        assert!(validate_association("viewer.desktop", "text/plain/extra").is_err());
        assert!(validate_association("viewer.desktop", "text/*").is_err());
    }

    #[test]
    fn linked_mimeapps_list_is_not_written() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("managed");
        let link = temp.path().join("mimeapps.list");
        fs::write(&target, []).unwrap();
        assert!(ensure_mimeapps_writable(&link).is_ok());
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            ensure_mimeapps_writable(&link),
            Err(MIMEAPPS_SYMLINK_ERROR.into())
        );
        assert!(ensure_mimeapps_writable(&target).is_ok());
    }
}
