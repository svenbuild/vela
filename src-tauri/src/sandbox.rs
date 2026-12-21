// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Helper programs that parse untrusted files (thumbnailers, RAR tools). On Linux they run
//! inside bubblewrap when it is installed and works: they see the system folders, the input
//! file read-only and one writable output folder, and nothing else; no network, a new
//! session, only the environment variables they need, and they die with Vela. Without bubblewrap they run directly, like in Thunar or
//! Dolphin.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::process_runner::CapturedOutput;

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
        return linux::sandboxed(bwrap, program, read_only, writable);
    }
    let _ = (read_only, writable);
    Command::new(program)
}

/// Whether bubblewrap itself failed (it reports as `bwrap: ...`), not the program inside.
pub fn sandbox_failed(output: &CapturedOutput) -> bool {
    #[cfg(target_os = "linux")]
    if linux::BWRAP.is_some() && !output.is_success() {
        return output.stderr.trim_start().starts_with("bwrap:");
    }
    let _ = output;
    false
}

/// A new folder inside `parent` that only this user can open, for a helper's output.
pub fn private_folder(parent: &Path, prefix: &str) -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.tempdir_in(parent)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::LazyLock;
    use std::time::Duration;

    /// Environment variables a sandboxed program gets from Vela; others are dropped.
    const PASSED_ENVIRONMENT: &[&str] = &[
        "PATH",
        "LANG",
        "LANGUAGE",
        "LC_ALL",
        "LC_CTYPE",
        "XDG_DATA_DIRS",
    ];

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
        // Without it, a program that uses fonts scans them all at every start.
        "/var/cache/fontconfig",
    ];

    fn in_system_folder(path: &Path) -> bool {
        SYSTEM_FOLDERS.iter().any(|folder| path.starts_with(folder))
    }

    /// The path that reaches `path` inside the sandbox, and the bind it needs, if any. A path
    /// in the system folders is there already, links included (`/usr/bin/unrar` through
    /// `/etc/alternatives`, `/run/current-system/sw/bin/true` into `/nix/store`); binding over
    /// a link fails. Another file is bound from its real location to its own path, so a
    /// program keeps its name as argv[0] (multi-call programs such as coreutils need it).
    fn reach(path: &Path) -> (PathBuf, Option<[OsString; 3]>) {
        let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let bind = |destination: &Path| {
            Some([
                OsString::from("--ro-bind"),
                real.clone().into(),
                destination.into(),
            ])
        };
        match (in_system_folder(path), in_system_folder(&real)) {
            (true, true) => (path.to_path_buf(), None),
            (false, _) => (path.to_path_buf(), bind(path)),
            (true, false) => (real.clone(), bind(&real)),
        }
    }

    /// bwrap arguments up to `--`, and the path to run `program` by.
    pub fn sandbox_args(
        program: &Path,
        read_only: &[&Path],
        writable: Option<&Path>,
    ) -> (Vec<OsString>, PathBuf) {
        let mut args: Vec<OsString> = ["--unshare-all", "--die-with-parent", "--new-session"]
            .map(OsString::from)
            .to_vec();
        for folder in SYSTEM_FOLDERS {
            args.extend(["--ro-bind-try", folder, folder].map(OsString::from));
        }
        args.extend(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"].map(OsString::from));
        let (program_path, program_bind) = reach(program);
        let binds = read_only.iter().map(|path| reach(path).1);
        args.extend(
            std::iter::once(program_bind)
                .chain(binds)
                .flatten()
                .flatten(),
        );
        match writable {
            Some(folder) => {
                args.extend([OsString::from("--bind"), folder.into(), folder.into()]);
                args.extend([OsString::from("--chdir"), folder.into()]);
                args.extend([OsString::from("--setenv"), "HOME".into(), folder.into()]);
            }
            None => args.extend(["--chdir", "/"].map(OsString::from)),
        }
        args.push("--".into());
        (args, program_path)
    }

    pub fn sandboxed(
        bwrap: &Path,
        program: &Path,
        read_only: &[&Path],
        writable: Option<&Path>,
    ) -> Command {
        let (args, program_path) = sandbox_args(program, read_only, writable);
        let mut command = Command::new(bwrap);
        // bwrap hands its environment to the program, so it starts with a clean one. Callers
        // may still set variables on the returned command.
        command.env_clear().envs(
            PASSED_ENVIRONMENT
                .iter()
                .filter_map(|name| Some((name, std::env::var_os(name)?))),
        );
        command.args(args).arg(program_path);
        command
    }

    /// bwrap, when it is installed and can start a sandbox here (not inside Flatpak, for one).
    pub static BWRAP: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        let bwrap = super::find_program("bwrap")?;
        let probe = super::find_program("true")?;
        let works = crate::process_runner::run_command_captured(
            sandboxed(&bwrap, &probe, &[], None),
            None,
            Duration::from_secs(5),
        )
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

    /// bwrap is installed and a minimal sandbox starts, so Vela's own must start too.
    fn sandbox_expected() -> bool {
        find_program("bwrap").is_some_and(|bwrap| {
            Command::new(bwrap)
                .args(["--ro-bind", "/", "/", "--", "/bin/sh", "-c", "true"])
                .status()
                .is_ok_and(|status| status.success())
        })
    }

    /// Runs `program` (a shell) in the sandbox: it copies the input and tries to read a file
    /// it was not given.
    fn assert_sandboxed(program: &Path) {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("input.txt");
        let secret = temp.path().join("secret.txt");
        let output = temp.path().join("out");
        std::fs::write(&input, b"in").unwrap();
        std::fs::write(&secret, b"secret").unwrap();
        std::fs::create_dir(&output).unwrap();

        // Cargo sets CARGO_MANIFEST_DIR for tests; the sandbox must not pass it on.
        let script = format!(
            "cat '{}' > '{}/copy'; cat '{}' > '{}/leak' 2>/dev/null; printf %s \"$CARGO_MANIFEST_DIR\" > '{}/env'; true",
            input.display(),
            output.display(),
            secret.display(),
            output.display(),
            output.display()
        );
        let mut command = command(program, &[&input], Some(&output));
        command.args(["-c", &script]);
        let status = command.status().unwrap();

        assert!(status.success(), "{}", program.display());
        assert_eq!(std::fs::read(output.join("copy")).unwrap(), b"in");
        assert_eq!(
            linux::BWRAP.is_some(),
            sandbox_expected(),
            "sandbox fell back"
        );
        if linux::BWRAP.is_some() {
            assert_eq!(std::fs::read(output.join("leak")).unwrap_or_default(), b"");
            assert_eq!(std::fs::read(output.join("env")).unwrap(), b"");
        }
    }

    #[test]
    fn sandboxed_program_sees_only_its_input_and_output() {
        // On NixOS `sh` in PATH is a link into /nix/store.
        assert_sandboxed(&find_program("sh").unwrap());
    }

    #[test]
    fn linked_program_outside_the_system_folders_runs() {
        let temp = tempfile::tempdir().unwrap();
        let link = temp.path().join("my-sh");
        std::os::unix::fs::symlink(find_program("sh").unwrap(), &link).unwrap();
        assert_sandboxed(&link);
    }

    #[test]
    fn bwrap_errors_mean_the_sandbox_is_unavailable() {
        use std::os::unix::process::ExitStatusExt;
        let failed = |stderr: &str| CapturedOutput {
            status: std::process::ExitStatus::from_raw(256),
            stdout: String::new(),
            stderr: stderr.to_string(),
        };
        assert_eq!(
            sandbox_failed(&failed("bwrap: Can't mount on symlink destination")),
            linux::BWRAP.is_some()
        );
        assert!(!sandbox_failed(&failed("thumbnailer: bad file")));
    }
}
