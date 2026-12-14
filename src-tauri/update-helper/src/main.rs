// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

#![windows_subsystem = "windows"]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    windows_update::run();
}

#[cfg(windows)]
mod windows_update {
    use std::fs;
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;
    use vela_maintenance::verified_file;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

    fn wait_for_exit(pid: u32) -> io::Result<()> {
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                let error = io::Error::last_os_error();
                // A fast exit may have released the PID before this process started.
                return if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                    Ok(())
                } else {
                    Err(error)
                };
            }
            let result = WaitForSingleObject(handle, 60_000);
            CloseHandle(handle);
            if result != WAIT_OBJECT_0 {
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
        }
        Ok(())
    }

    fn replace(from: &Path, to: &Path) -> io::Result<()> {
        // Antivirus scans can briefly hold the file after Windows releases the old image.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match fs::rename(from, to) {
                Err(e)
                    if matches!(e.raw_os_error(), Some(5 | 32))
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                result => return result,
            }
        }
    }

    fn launch(app: &Path) -> io::Result<()> {
        Command::new(app).spawn().map(|_| ())
    }

    fn install(
        app: &Path,
        staged: &Path,
        expected: &str,
        restart: impl Fn(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let verified = verified_file(staged, expected)?;
        if staged.ends_with("setup.exe") {
            // NSIS requires /D as the final, unquoted argument, even for paths with spaces.
            let status = Command::new(staged)
                .args(["/S", "/UPDATE"])
                .raw_arg("/D=".to_owned() + &app.parent().unwrap().to_string_lossy())
                .status()?;
            if !status.success() {
                return Err(io::Error::other(status.to_string()));
            }
            return restart(app);
        }

        // Back up before the same-volume rename. The live path is never missing.
        let backup = staged.with_file_name("previous.exe");
        fs::copy(app, &backup)?;
        drop(verified);
        if let Err(error) = replace(staged, app) {
            let _ = fs::remove_file(backup);
            return Err(error);
        }
        // Reopen the final path under a read lock. Never launch a swapped payload.
        if let Err(error) = verified_file(app, expected).and_then(|_locked| restart(app)) {
            replace(&backup, app)
                .map_err(|e| io::Error::other(format!("{e} ({})", backup.display())))?;
            return Err(error);
        }
        let _ = fs::remove_file(backup);
        Ok(())
    }

    pub fn run() {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let [pid, target, payload, digest, failure] = args.as_slice() else {
            return;
        };
        let Ok(pid) = pid.to_string_lossy().parse::<u32>() else {
            return;
        };
        let app = Path::new(target);
        let staged = Path::new(payload);
        if !app.is_absolute()
            || !staged.is_absolute()
            || !(staged.ends_with("setup.exe") || staged.ends_with("portable.exe"))
        {
            return;
        }
        let exited = wait_for_exit(pid);
        let can_restart = exited.is_ok();
        let result = exited.and_then(|_| install(app, staged, &digest.to_string_lossy(), launch));
        let _ = fs::remove_file(staged);
        let _ = fs::remove_dir(staged.parent().unwrap());
        if let Err(error) = result {
            let message: Vec<_> = format!("{}\n{error}\0", failure.to_string_lossy())
                .encode_utf16()
                .collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    windows_sys::w!("Vela"),
                    MB_ICONERROR,
                );
            }
            if can_restart && !staged.with_file_name("previous.exe").exists() {
                let _ = launch(app);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sha2::{Digest, Sha256};

        #[test]
        fn portable_replaces_only_the_app_and_rolls_back_a_failed_launch() {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("My Vela.exe");
            let data = dir.path().join("vela-data");
            let staged = dir.path().join("portable.exe");
            fs::write(&app, b"old").unwrap();
            fs::write(&data, b"kept").unwrap();
            let hash: String = Sha256::digest(b"new")
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            fs::write(&staged, b"changed").unwrap();
            assert!(install(&app, &staged, &hash, |_| panic!()).is_err());
            fs::write(&staged, b"new").unwrap();
            assert!(install(&app, &staged, &hash, |_| Err(io::Error::other("failed"))).is_err());
            assert_eq!(fs::read(&app).unwrap(), b"old");
            fs::write(&staged, b"new").unwrap();
            install(&app, &staged, &hash, |path| {
                assert_eq!(fs::read(path)?, b"new");
                Ok(())
            })
            .unwrap();
            assert_eq!(fs::read(data).unwrap(), b"kept");
            assert!(!dir.path().join("previous.exe").exists());
        }
    }
}
