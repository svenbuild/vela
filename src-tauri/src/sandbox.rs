// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Helper programs that parse untrusted files (thumbnailers, RAR tools). On Linux they run
//! inside bubblewrap when it is installed and works: they see the system folders, the input
//! file read-only and one writable output folder, and nothing else; no network, a new
//! session, and they die with Vela. Without bubblewrap they run directly, like in Thunar or
//! Dolphin.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The path of `program`, looked up in `PATH` unless it already is a path.
pub fn find_program(program: &str) -> Option<PathBuf> {
    let program_path = Path::new(program);
    if program_path.components().count() > 1 {
        return program_path.is_file().then(|| program_path.to_path_buf());
    }
    let names: Vec<String> = if cfg!(windows) && program_path.extension().is_none() {
        vec![format!("{program}.exe"), program.to_string()]
    } else {
        vec![program.to_string()]
    };
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|candidate| candidate.is_file())
}

/// A command for `program` that can only read `read_only` and only write `writable`.
pub fn command(program: &Path, read_only: &[&Path], writable: Option<&Path>) -> Command {
    #[cfg(target_os = "linux")]
    if let Some(bwrap) = linux::BWRAP.as_ref() {
        let mut command = Command::new(bwrap);
        command
            .args(linux::sandbox_args(program, read_only, writable))
            .arg(program);
        return command;
    }
    let _ = (read_only, writable);
    Command::new(program)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::LazyLock;
    use std::time::Duration;

    /// Read-only system folders. Missing ones are skipped.
    const SYSTEM_FOLDERS: &[&str] = &[
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib32",
        "/lib64",
        "/etc",
        "/opt",
        "/nix/store",
        "/run/current-system",
    ];

    pub fn sandbox_args(
        program: &Path,
        read_only: &[&Path],
        writable: Option<&Path>,
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["--unshare-all", "--die-with-parent", "--new-session"]
            .map(OsString::from)
            .to_vec();
        for folder in SYSTEM_FOLDERS {
            args.extend(["--ro-bind-try", folder, folder].map(OsString::from));
        }
        args.extend(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"].map(OsString::from));
        for path in std::iter::once(program).chain(read_only.iter().copied()) {
            args.extend([OsString::from("--ro-bind"), path.into(), path.into()]);
        }
        match writable {
            Some(folder) => {
                args.extend([OsString::from("--bind"), folder.into(), folder.into()]);
                args.extend([OsString::from("--chdir"), folder.into()]);
                args.extend([OsString::from("--setenv"), "HOME".into(), folder.into()]);
            }
            None => args.extend(["--chdir", "/"].map(OsString::from)),
        }
        args.push("--".into());
        args
    }

    /// bwrap, when it is installed and can start a sandbox here (not inside Flatpak, for one).
    pub static BWRAP: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        let bwrap = super::find_program("bwrap")?;
        let probe = super::find_program("true")?;
        let mut command = Command::new(&bwrap);
        command.args(sandbox_args(&probe, &[], None)).arg(&probe);
        let works =
            crate::process_runner::run_command_captured(command, None, Duration::from_secs(5))
                .is_ok_and(|output| output.is_success());
        if !works {
            log::warn!("bubblewrap does not work here; helper programs run without a sandbox");
        }
        works.then_some(bwrap)
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn sandboxed_program_sees_only_its_input_and_output() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("input.txt");
        let secret = temp.path().join("secret.txt");
        let output = temp.path().join("out");
        std::fs::write(&input, b"in").unwrap();
        std::fs::write(&secret, b"secret").unwrap();
        std::fs::create_dir(&output).unwrap();

        let sh = find_program("sh").unwrap();
        let script = format!(
            "cat '{}' > '{}/copy'; cat '{}' > '{}/leak' 2>/dev/null; true",
            input.display(),
            output.display(),
            secret.display(),
            output.display()
        );
        let mut command = command(&sh, &[&input], Some(&output));
        command.args(["-c", &script]);
        let status = command.status().unwrap();

        assert!(status.success());
        assert_eq!(std::fs::read(output.join("copy")).unwrap(), b"in");
        if linux::BWRAP.is_some() {
            assert_eq!(std::fs::read(output.join("leak")).unwrap_or_default(), b"");
        }
    }
}
