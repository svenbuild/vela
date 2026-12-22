// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug)]
#[allow(dead_code)]
pub enum ProcessRunError {
    SpawnFailed(std::io::Error),
    WaitFailed(std::io::Error),
    TimedOut(Duration),
    Cancelled,
    OutputTooLarge,
    /// The files for the program's output could not be created.
    CaptureFailed(std::io::Error),
}

impl ProcessRunError {
    pub fn is_missing_program(&self) -> bool {
        matches!(self, Self::SpawnFailed(spawn_error) if spawn_error.kind() == std::io::ErrorKind::NotFound)
    }

    pub fn describe(&self, program: &str) -> String {
        match self {
            _ if self.is_missing_program() => format!("{} is not installed", program),
            Self::TimedOut(timeout) => {
                format!(
                    "{} did not finish in {} seconds",
                    program,
                    timeout.as_secs()
                )
            }
            Self::Cancelled => format!("{} was cancelled", program),
            Self::OutputTooLarge => format!("{} wrote too much output", program),
            Self::CaptureFailed(capture_error) => {
                format!(
                    "Failed to capture the output of {}: {}",
                    program, capture_error
                )
            }
            Self::SpawnFailed(run_error) | Self::WaitFailed(run_error) => {
                format!("Failed to run {}: {}", program, run_error)
            }
        }
    }
}

pub struct ProcessRunOutput {
    #[cfg(windows)]
    pub stdout: Vec<u8>,
    pub status: ExitStatus,
}

impl ProcessRunOutput {
    pub fn is_success(&self) -> bool {
        self.status.success()
    }
}

const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The child and the programs it starts. On Unix that is the process group the child leads
/// (see `run_command_captured_until`). On Windows the child is put in a job object right
/// after it starts, which kills them all when it is closed; a program it starts in that
/// first moment can escape.
struct ProcessTree {
    #[cfg(windows)]
    job: Option<windows::Win32::Foundation::HANDLE>,
}

impl ProcessTree {
    fn new(child: &Child) -> Self {
        #[cfg(windows)]
        {
            let job = job_for(child)
                .inspect_err(|error| {
                    log::warn!(
                        "Programs started by process {} cannot be stopped with it: {}",
                        child.id(),
                        error
                    )
                })
                .ok();
            Self { job }
        }
        #[cfg(not(windows))]
        {
            let _ = child;
            Self {}
        }
    }

    fn kill(&self, child: &mut Child) {
        #[cfg(unix)]
        if let Ok(process_id) = i32::try_from(child.id()) {
            // Only reaches a group when the child leads one.
            unsafe {
                libc::kill(-process_id, libc::SIGKILL);
            }
        }
        #[cfg(windows)]
        if let Some(job) = self.job {
            let _ = unsafe { windows::Win32::System::JobObjects::TerminateJobObject(job, 1) };
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// A job object that holds `child` and kills everything in it when it is closed.
#[cfg(windows)]
fn job_for(child: &Child) -> windows::core::Result<windows::Win32::Foundation::HANDLE> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    let job = unsafe { CreateJobObjectW(None, windows::core::PCWSTR::null()) }?;
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let result = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .and_then(|()| unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) });
    if let Err(error) = result {
        let _ = unsafe { CloseHandle(job) };
        return Err(error);
    }
    Ok(job)
}

#[cfg(windows)]
impl Drop for ProcessTree {
    fn drop(&mut self) {
        if let Some(job) = self.job {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(job) };
        }
    }
}

/// Tells when a child exits, so its result does not wait for the next poll.
struct ExitSignal {
    #[cfg(target_os = "linux")]
    process: Option<std::os::fd::OwnedFd>,
}

impl ExitSignal {
    #[cfg(target_os = "linux")]
    fn new(child: &Child) -> Self {
        use std::os::fd::FromRawFd;

        // SAFETY: the kernel returns a new descriptor that nothing else owns, or -1 before
        // Linux 5.3.
        let process = unsafe {
            let fd = libc::syscall(libc::SYS_pidfd_open, child.id() as libc::pid_t, 0);
            (fd >= 0).then(|| std::os::fd::OwnedFd::from_raw_fd(fd as i32))
        };
        Self { process }
    }

    #[cfg(not(target_os = "linux"))]
    fn new(_child: &Child) -> Self {
        Self {}
    }

    /// Returns when the child exits, at the latest after `timeout`.
    fn wait(&self, timeout: Duration) {
        #[cfg(target_os = "linux")]
        if let Some(process) = &self.process {
            use std::os::fd::AsRawFd;

            let mut exit = libc::pollfd {
                fd: process.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: `exit` is one valid entry.
            if unsafe { libc::poll(&mut exit, 1, timeout.as_millis() as i32) } >= 0 {
                return;
            }
        }
        std::thread::sleep(timeout);
    }
}

/// Waits for the child. `should_stop` is asked between polls; when it returns an error, or
/// the timeout passes, the child and the programs it started are killed and that error is
/// returned.
fn wait_until_done(
    child: &mut Child,
    timeout: Duration,
    should_stop: &dyn Fn() -> Option<ProcessRunError>,
) -> Result<ExitStatus, ProcessRunError> {
    let deadline = Instant::now() + timeout;
    let tree = ProcessTree::new(child);
    let exit = ExitSignal::new(child);

    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                let stop = if Instant::now() >= deadline {
                    Some(ProcessRunError::TimedOut(timeout))
                } else {
                    should_stop()
                };
                if let Some(error) = stop {
                    tree.kill(child);
                    return Err(error);
                }
                exit.wait(POLL_INTERVAL);
            }
            Err(error) => {
                tree.kill(child);
                return Err(ProcessRunError::WaitFailed(error));
            }
        }
    }
}

fn hide_console_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Runs a child process to completion (or kills it on timeout) and returns its
/// captured stdout.
///
/// IMPORTANT: stdout is captured via a pipe but is only drained AFTER the child
/// reports exit via `try_wait`. This means callers must only use this helper
/// for commands whose stdout fits in the OS pipe buffer (~64 KB on both
/// Windows and Linux). A child that produces more output will block on its
/// stdout write and be killed by the timeout even when it would otherwise
/// have completed quickly. stderr is discarded to avoid the same risk.
pub fn run_command_blocking(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<ProcessRunOutput, ProcessRunError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hide_console_window(&mut command);

    let mut child = command.spawn().map_err(ProcessRunError::SpawnFailed)?;
    wait_until_done(&mut child, timeout, &|| None)?;

    let output = child
        .wait_with_output()
        .map_err(ProcessRunError::WaitFailed)?;
    Ok(ProcessRunOutput {
        #[cfg(windows)]
        stdout: output.stdout,
        status: output.status,
    })
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn command_succeeds(program: &str, args: &[&str], timeout: Duration) -> bool {
    matches!(run_command_blocking(program, args, timeout), Ok(output) if output.is_success())
}

pub struct CapturedOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl CapturedOutput {
    pub fn is_success(&self) -> bool {
        self.status.success()
    }

    pub fn error_text(&self) -> String {
        let stderr = self.stderr.trim();

        if stderr.is_empty() {
            self.stdout.trim().to_string()
        } else {
            stderr.to_string()
        }
    }
}

/// Output kept from each stream by `run_command_captured`.
#[cfg(unix)]
pub(crate) const DEFAULT_MAX_OUTPUT_BYTES: u64 = 1024 * 1024;

fn read_captured(file: &std::fs::File, max_bytes: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = file;
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(0)).is_ok() {
        let _ = file.take(max_bytes).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).to_string()
}

/// Runs a prepared command with optional stdin input and returns its stdout
/// and stderr.
///
/// Output goes to temporary files instead of pipes: mount helpers such as
/// sshfs leave a background process running that inherits the output handles,
/// so reading a pipe until it closes would block for as long as the mount
/// lives. The command also runs in a new session without a controlling
/// terminal, so helpers like udisksctl and ssh cannot wait on a password
/// prompt in the terminal the app was started from.
#[cfg(unix)]
pub fn run_command_captured(
    command: Command,
    stdin_input: Option<&str>,
    timeout: Duration,
) -> Result<CapturedOutput, ProcessRunError> {
    run_command_captured_until(
        command,
        stdin_input,
        timeout,
        DEFAULT_MAX_OUTPUT_BYTES,
        &|| false,
    )
}

/// Like `run_command_captured`, but also stops the command once `cancelled` returns true or
/// one of its outputs grows past `max_output_bytes`. Stopping kills the whole process group.
pub fn run_command_captured_until(
    mut command: Command,
    stdin_input: Option<&str>,
    timeout: Duration,
    max_output_bytes: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<CapturedOutput, ProcessRunError> {
    use std::io::Write;

    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    hide_console_window(&mut command);

    let stdout_file = tempfile::tempfile().map_err(ProcessRunError::CaptureFailed)?;
    let stderr_file = tempfile::tempfile().map_err(ProcessRunError::CaptureFailed)?;

    command
        .stdin(if stdin_input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::from(
            stdout_file
                .try_clone()
                .map_err(ProcessRunError::CaptureFailed)?,
        ))
        .stderr(Stdio::from(
            stderr_file
                .try_clone()
                .map_err(ProcessRunError::CaptureFailed)?,
        ));

    if cancelled() {
        return Err(ProcessRunError::Cancelled);
    }
    let mut child = command.spawn().map_err(ProcessRunError::SpawnFailed)?;

    if let (Some(input), Some(mut stdin)) = (stdin_input, child.stdin.take()) {
        let _ = stdin.write_all(input.as_bytes());
    }

    let output_too_large = || {
        [&stdout_file, &stderr_file].iter().any(|file| {
            file.metadata()
                .is_ok_and(|metadata| metadata.len() > max_output_bytes)
        })
    };
    let status = wait_until_done(&mut child, timeout, &|| {
        if cancelled() {
            return Some(ProcessRunError::Cancelled);
        }
        output_too_large().then_some(ProcessRunError::OutputTooLarge)
    })?;
    // A child that wrote too much and exited between two polls; never return cut output.
    if output_too_large() {
        return Err(ProcessRunError::OutputTooLarge);
    }

    Ok(CapturedOutput {
        status,
        stdout: read_captured(&stdout_file, max_output_bytes),
        stderr: read_captured(&stderr_file, max_output_bytes),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_exit_of_a_child_ends_the_wait() {
        let mut child = Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
        let exit = ExitSignal::new(&child);
        let started = Instant::now();
        exit.wait(Duration::from_secs(20));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(3));

        let mut child = Command::new("sleep").arg("20").spawn().unwrap();
        let exit = ExitSignal::new(&child);
        exit.wait(Duration::from_millis(1));
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn captured_run_returns_when_a_background_child_keeps_the_output_open() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 5 & echo started; echo warning >&2"]);
        let started_at = Instant::now();

        let output = run_command_captured(command, None, Duration::from_secs(10))
            .expect("command should run");

        assert!(started_at.elapsed() < Duration::from_secs(3));
        assert!(output.is_success());
        assert_eq!(output.stdout.trim(), "started");
        assert_eq!(output.stderr.trim(), "warning");
    }

    #[test]
    fn captured_run_passes_stdin_input() {
        let mut command = Command::new("sh");
        command.args(["-c", "read first_line; echo \"got $first_line\""]);

        let output = run_command_captured(command, Some("secret\n"), Duration::from_secs(5))
            .expect("command should run");

        assert_eq!(output.stdout.trim(), "got secret");
    }

    #[test]
    fn captured_run_kills_a_command_that_runs_past_the_timeout() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 10"]);

        let result = run_command_captured(command, None, Duration::from_millis(200));

        assert!(matches!(result, Err(ProcessRunError::TimedOut(_))));
    }

    #[test]
    fn timeout_kills_the_whole_process_group() {
        let temp = tempfile::tempdir().unwrap();
        let marker = temp.path().join("survived");
        let mut command = Command::new("sh");
        command.args([
            "-c",
            &format!("(sleep 1; touch '{}') & sleep 10", marker.display()),
        ]);

        let result = run_command_captured(command, None, Duration::from_millis(200));

        assert!(matches!(result, Err(ProcessRunError::TimedOut(_))));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!marker.exists(), "the background child kept running");
    }

    #[test]
    fn captured_run_stops_when_cancelled_or_when_output_grows_too_large() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 10"]);
        let result =
            run_command_captured_until(command, None, Duration::from_secs(10), 1024, &|| true);
        assert!(matches!(result, Err(ProcessRunError::Cancelled)));

        let mut command = Command::new("sh");
        command.args(["-c", "yes"]);
        let result =
            run_command_captured_until(command, None, Duration::from_secs(10), 1024, &|| false);
        assert!(matches!(result, Err(ProcessRunError::OutputTooLarge)));

        // Can exit before the first poll; the size is checked after it ended too.
        let mut command = Command::new("sh");
        command.args(["-c", "head -c 5000 /dev/zero"]);
        let result =
            run_command_captured_until(command, None, Duration::from_secs(10), 1024, &|| false);
        assert!(matches!(result, Err(ProcessRunError::OutputTooLarge)));

        let mut command = Command::new("sh");
        command.args(["-c", "head -c 5000 /dev/zero | tr '\\0' a"]);
        let output =
            run_command_captured_until(command, None, Duration::from_secs(10), 1_000_000, &|| {
                false
            })
            .unwrap();
        assert_eq!(output.stdout.len(), 5000);
    }

    #[test]
    fn captured_run_has_no_controlling_terminal() {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "if (: < /dev/tty) 2>/dev/null; then echo has-terminal; else echo no-terminal; fi",
        ]);

        let output = run_command_captured(command, None, Duration::from_secs(5))
            .expect("command should run");

        assert_eq!(output.stdout.trim(), "no-terminal");
    }
}
