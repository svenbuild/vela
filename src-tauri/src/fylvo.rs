// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! The context menu commands of a Fylvo Desktop drive. They are passed to Fylvo Desktop as
//! command line options, as its own file manager entries do.

use std::path::PathBuf;

/// The option Fylvo Desktop takes for each menu command.
fn option_for(action: &str) -> Option<&'static str> {
    match action {
        "pin" => Some("--pin"),
        "unpin" => Some("--unpin"),
        "view-online" => Some("--view-online"),
        "copy-share-link" => Some("--copy-share-link"),
        _ => None,
    }
}

/// Fylvo Desktop writes the path of its program into its Dolphin menu at every start, so this
/// also finds an AppImage. Without that file the program is looked up in PATH.
fn program() -> PathBuf {
    dirs::data_dir()
        .map(|dir| dir.join("kio/servicemenus/fylvo-desktop.desktop"))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|menu| program_of_menu(&menu))
        .unwrap_or_else(|| PathBuf::from("fylvo-desktop"))
}

/// The program of the first `Exec=` line, quoted or not.
fn program_of_menu(menu: &str) -> Option<PathBuf> {
    let exec = menu
        .lines()
        .find_map(|line| line.trim().strip_prefix("Exec="))?
        .trim();
    let program = match exec.strip_prefix('"') {
        Some(quoted) => {
            let mut program = String::new();
            let mut chars = quoted.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => program.push(chars.next()?),
                    _ => program.push(c),
                }
            }
            program
        }
        None => exec.split_whitespace().next()?.to_string(),
    };
    (!program.is_empty()).then(|| PathBuf::from(program))
}

/// Runs a menu command for one path. Fylvo Desktop hands it to its running instance and exits,
/// or starts with it; Vela does not wait for either.
#[tauri::command]
pub fn run_fylvo_action(action: String, path: String) -> Result<(), String> {
    let option = option_for(&action).ok_or_else(|| format!("Unknown Fylvo action: {action}"))?;
    if !std::path::Path::new(&path).is_absolute()
        || !crate::dir_reader::path_is_on_fylvo_drive(&path)
    {
        return Err(format!("{path} is not on a Fylvo drive"));
    }
    let program = program();
    let mut child = std::process::Command::new(&program)
        .arg(option)
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start {}: {error}", program.display()))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_is_read_from_the_dolphin_menu() {
        let menu = "[Desktop Entry]\nType=Service\n\n[Desktop Action fylvopin]\nName=Fylvo: Always keep on this device\nExec=\"/home/a b/Fylvo \\\"x\\\".AppImage\" --pin %f\n";
        assert_eq!(
            program_of_menu(menu),
            Some(PathBuf::from("/home/a b/Fylvo \"x\".AppImage"))
        );
        assert_eq!(
            program_of_menu("Exec=fylvo-desktop --pin %f"),
            Some(PathBuf::from("fylvo-desktop"))
        );
        assert_eq!(program_of_menu("Name=Fylvo"), None);
    }

    #[test]
    fn only_known_actions_are_passed() {
        assert_eq!(option_for("pin"), Some("--pin"));
        assert_eq!(option_for("--pin"), None);
        assert_eq!(option_for("delete"), None);
    }
}
