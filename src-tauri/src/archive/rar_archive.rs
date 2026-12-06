// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! RAR has no license-compatible Rust decoder, so an installed tool (unrar, bsdtar or 7-Zip)
//! does the decoding. The tool first lists the archive and Vela checks every name; nothing is
//! unpacked before that. Then the tool unpacks once into a private hidden folder inside the
//! destination (same file system), and each listed file is moved into place with the same
//! path checks as every other format. The tools run in the sandbox from `crate::sandbox`.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process_runner::{run_command_captured_until, CapturedOutput, ProcessRunError};
use crate::sandbox;

use super::extract::ExtractOptions;
use super::extract_output::{
    finish_plan, push_planned, safe_entry_path, EntryWriter, PlannedEntry,
};
use super::jobs::{
    ProgressSink, ARCHIVE_ERROR_RAR_ENCRYPTED, ARCHIVE_ERROR_RAR_TOOL_MISSING,
    ARCHIVE_ERROR_TOO_MANY_ENTRIES, ARCHIVE_JOB_CANCELLED,
};

const LIST_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_LISTING_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXTRACT_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;
/// unrar's exit code for a missing or wrong password.
const UNRAR_BAD_PASSWORD: i32 = 11;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ToolKind {
    Unrar,
    Bsdtar,
    SevenZip,
}

/// unrar first: it knows every RAR5 feature.
const TOOL_NAMES: &[(&str, ToolKind)] = &[
    ("unrar", ToolKind::Unrar),
    // On Windows the built-in tar.exe is bsdtar.
    (
        if cfg!(windows) { "tar" } else { "bsdtar" },
        ToolKind::Bsdtar,
    ),
    ("7z", ToolKind::SevenZip),
    ("7zz", ToolKind::SevenZip),
];

pub struct RarTool {
    program: PathBuf,
    kind: ToolKind,
}

impl RarTool {
    pub fn new(program: PathBuf, kind: ToolKind) -> Self {
        Self { program, kind }
    }

    fn name(&self) -> String {
        self.program
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    }
}

fn installed_tools() -> Vec<RarTool> {
    TOOL_NAMES
        .iter()
        .filter_map(|(name, kind)| {
            sandbox::find_program(name).map(|path| RarTool::new(path, *kind))
        })
        .collect()
}

/// One entry of a tool's listing.
#[derive(Debug, PartialEq)]
struct Listed {
    name: String,
    is_dir: bool,
    size: u64,
    encrypted: bool,
}

impl Listed {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            is_dir: false,
            size: 0,
            encrypted: false,
        }
    }
}

impl ToolKind {
    fn list_args(self, archive: &Path) -> Vec<OsString> {
        let args: &[&str] = match self {
            ToolKind::Unrar => &["lt", "-c-", "-p-", "--"],
            ToolKind::Bsdtar => &["-tvf"],
            ToolKind::SevenZip => &["l", "-slt", "-p", "-sccUTF-8", "--"],
        };
        let mut args: Vec<OsString> = args.iter().map(OsString::from).collect();
        args.push(archive.into());
        args
    }

    fn extract_args(self, archive: &Path, folder: &Path) -> Vec<OsString> {
        let os = |text: &str| OsString::from(text);
        match self {
            ToolKind::Unrar => {
                let mut folder_arg = OsString::from(folder);
                folder_arg.push(std::path::MAIN_SEPARATOR_STR);
                vec![
                    os("x"),
                    os("-p-"),
                    os("-y"),
                    os("-idq"),
                    os("--"),
                    archive.into(),
                    folder_arg,
                ]
            }
            ToolKind::Bsdtar => vec![os("-x"), os("-f"), archive.into(), os("-C"), folder.into()],
            ToolKind::SevenZip => {
                let mut output_arg = OsString::from("-o");
                output_arg.push(folder);
                vec![
                    os("x"),
                    os("-y"),
                    os("-p"),
                    os("-bso0"),
                    os("-bsp0"),
                    output_arg,
                    os("--"),
                    archive.into(),
                ]
            }
        }
    }

    fn parse(self, output: &str) -> Vec<Listed> {
        match self {
            ToolKind::Unrar => {
                parse_key_value_listing(output, ": ", |entry, key, value| match key {
                    "Type" => entry.is_dir = value == "Directory",
                    "Size" => entry.size = value.parse().unwrap_or(0),
                    "Flags" => entry.encrypted |= value.contains("encrypted"),
                    _ => {}
                })
            }
            ToolKind::SevenZip => {
                // Entries follow the "----------" line; the lines before describe the archive.
                let entries = output
                    .split_once("\n----------")
                    .map_or("", |(_, entries)| entries);
                parse_key_value_listing(entries, " = ", |entry, key, value| match key {
                    "Folder" => entry.is_dir = value == "+",
                    "Size" => entry.size = value.parse().unwrap_or(0),
                    "Encrypted" => entry.encrypted = value == "+",
                    _ => {}
                })
            }
            ToolKind::Bsdtar => output.lines().filter_map(parse_bsdtar_line).collect(),
        }
    }
}

/// Reads "Key<separator>value" lines; each entry starts with its name key ("Name" or "Path").
fn parse_key_value_listing(
    output: &str,
    separator: &str,
    mut apply: impl FnMut(&mut Listed, &str, &str),
) -> Vec<Listed> {
    let mut entries: Vec<Listed> = Vec::new();
    for line in output.lines() {
        let Some((key, value)) = line.trim_start().split_once(separator) else {
            continue;
        };
        if key == "Name" || key == "Path" {
            entries.push(Listed::new(value));
        } else if let Some(entry) = entries.last_mut() {
            apply(entry, key, value.trim());
        }
    }
    entries
}

/// Reads one `bsdtar -tv` line: mode, links, owner, group, size, three date fields, name.
fn parse_bsdtar_line(line: &str) -> Option<Listed> {
    let mut rest = line;
    let mut fields = Vec::new();
    for _ in 0..8 {
        rest = rest.trim_start();
        let end = rest.find(' ')?;
        fields.push(&rest[..end]);
        rest = &rest[end..];
    }
    let name = rest.strip_prefix(' ')?;
    let name = match fields[0].chars().next()? {
        'l' => name.split(" -> ").next()?,
        _ => name.split(" link to ").next()?,
    };
    Some(Listed {
        is_dir: fields[0].starts_with('d'),
        size: fields[4].parse().unwrap_or(0),
        ..Listed::new(name)
    })
}

/// `Failed` lets the next tool try; `Fatal` stops (unsafe names, cancel, password, …).
enum ToolError {
    Failed(String),
    Fatal(String),
}

impl From<String> for ToolError {
    fn from(message: String) -> Self {
        ToolError::Fatal(message)
    }
}

fn mentions_encryption(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("encrypt") || text.contains("password")
}

fn run(
    tool: &RarTool,
    args: Vec<OsString>,
    archive: &Path,
    writable: Option<&Path>,
    max_output_bytes: u64,
    timeout: Duration,
    sink: Option<&ProgressSink>,
) -> Result<CapturedOutput, ToolError> {
    let mut command = sandbox::command(&tool.program, &[archive], writable);
    command.args(args).env("LC_ALL", "C.UTF-8");
    let cancelled = || sink.is_some_and(|progress_sink| progress_sink.check_cancelled().is_err());
    let output =
        match run_command_captured_until(command, None, timeout, max_output_bytes, &cancelled) {
            Ok(output) => output,
            Err(ProcessRunError::Cancelled) => {
                return Err(ToolError::Fatal(ARCHIVE_JOB_CANCELLED.to_string()))
            }
            Err(ProcessRunError::OutputTooLarge) if writable.is_none() => {
                return Err(ToolError::Fatal(ARCHIVE_ERROR_TOO_MANY_ENTRIES.to_string()))
            }
            Err(error) => return Err(ToolError::Failed(error.describe(&tool.name()))),
        };
    if output.is_success() {
        return Ok(output);
    }
    let error_text = output.error_text();
    let bad_password =
        tool.kind == ToolKind::Unrar && output.status.code() == Some(UNRAR_BAD_PASSWORD);
    if bad_password || mentions_encryption(&error_text) {
        return Err(ToolError::Fatal(ARCHIVE_ERROR_RAR_ENCRYPTED.to_string()));
    }
    Err(ToolError::Failed(format!(
        "{} could not read the RAR archive: {}",
        tool.name(),
        error_text
    )))
}

fn list(
    tool: &RarTool,
    archive: &Path,
    sink: Option<&ProgressSink>,
) -> Result<Vec<Listed>, ToolError> {
    let args = tool.kind.list_args(archive);
    let output = run(
        tool,
        args,
        archive,
        None,
        MAX_LISTING_BYTES,
        LIST_TIMEOUT,
        sink,
    )?;
    let listed = tool.kind.parse(&output.stdout);
    if listed.is_empty() {
        return Err(ToolError::Failed(format!(
            "{} listed no files in the RAR archive",
            tool.name()
        )));
    }
    if listed.iter().any(|entry| entry.encrypted) {
        return Err(ToolError::Fatal(ARCHIVE_ERROR_RAR_ENCRYPTED.to_string()));
    }
    Ok(listed)
}

/// The plan for a listing. Fails on absolute paths and `..` before anything is unpacked.
fn plan_listed(
    listed: &[Listed],
    sink: Option<&ProgressSink>,
) -> Result<Vec<PlannedEntry>, String> {
    let mut entries = Vec::new();
    for (archive_index, entry) in listed.iter().enumerate() {
        let planned = PlannedEntry {
            relative_path: safe_entry_path(Path::new(&entry.name))?,
            is_dir: entry.is_dir,
            size: entry.size,
            archive_index,
        };
        push_planned(&mut entries, planned, sink)?;
    }
    Ok(entries)
}

/// Runs `attempt` with each tool until one works. Keeps the last error.
fn with_each_tool<T>(
    tools: &[RarTool],
    mut attempt: impl FnMut(&RarTool) -> Result<T, ToolError>,
) -> Result<T, String> {
    let mut last_error = None;
    for tool in tools {
        match attempt(tool) {
            Ok(value) => return Ok(value),
            Err(ToolError::Fatal(message)) => return Err(message),
            Err(ToolError::Failed(message)) => {
                log::warn!("{}", message);
                last_error = Some(message);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| ARCHIVE_ERROR_RAR_TOOL_MISSING.to_string()))
}

fn resolve(path: &Path) -> Result<PathBuf, String> {
    dunce::canonicalize(path).map_err(|error| format!("Failed to resolve archive: {}", error))
}

pub fn plan(archive: &Path, sink: Option<&ProgressSink>) -> Result<Vec<PlannedEntry>, String> {
    plan_with(&installed_tools(), archive, sink)
}

fn plan_with(
    tools: &[RarTool],
    archive: &Path,
    sink: Option<&ProgressSink>,
) -> Result<Vec<PlannedEntry>, String> {
    let archive = resolve(archive)?;
    with_each_tool(tools, |tool| {
        Ok(plan_listed(&list(tool, &archive, sink)?, sink)?)
    })
}

pub fn extract(archive: &Path, dest_dir: &Path, options: ExtractOptions<'_>) -> Result<(), String> {
    extract_with(&installed_tools(), archive, dest_dir, options)
}

fn extract_with(
    tools: &[RarTool],
    archive: &Path,
    dest_dir: &Path,
    options: ExtractOptions<'_>,
) -> Result<(), String> {
    let archive = resolve(archive)?;
    with_each_tool(tools, |tool| {
        let listed = list(tool, &archive, options.sink)?;
        extract_listed(tool, &archive, &listed, dest_dir, &options)
    })
}

/// A hidden folder only this user can open, inside the destination.
fn create_staging_folder(dest_dir: &Path) -> Result<tempfile::TempDir, String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".vela-rar-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder
        .tempdir_in(dest_dir)
        .map_err(|error| format!("Failed to create temporary folder: {}", error))
}

/// Where the tool put `name`. Fails when a folder on the way is a link out of `staging`.
fn staged_path(staging: &Path, name: &str) -> Result<PathBuf, String> {
    let relative_path = safe_entry_path(Path::new(name))?;
    let staged = staging.join(&relative_path);
    let parent = staged.parent().unwrap_or(staging);
    match dunce::canonicalize(parent) {
        Ok(resolved) if resolved == parent => Ok(staged),
        Ok(_) => Err("Extraction blocked due to unsafe output path".to_string()),
        Err(_) => Ok(staged),
    }
}

fn extract_listed(
    tool: &RarTool,
    archive: &Path,
    listed: &[Listed],
    dest_dir: &Path,
    options: &ExtractOptions<'_>,
) -> Result<(), ToolError> {
    let entries = finish_plan(plan_listed(listed, options.sink)?, options.root_folder)?;
    let mut writer = EntryWriter::start(
        archive,
        dest_dir,
        entries,
        options.conflict_resolutions,
        options.sink,
    )?;
    let staging_folder = create_staging_folder(dest_dir)?;
    let staging = dunce::canonicalize(staging_folder.path())
        .map_err(|error| format!("Failed to resolve temporary folder: {}", error))?;

    let args = tool.kind.extract_args(archive, &staging);
    run(
        tool,
        args,
        archive,
        Some(&staging),
        MAX_EXTRACT_OUTPUT_BYTES,
        EXTRACT_TIMEOUT,
        options.sink,
    )?;

    for (archive_index, entry) in listed.iter().enumerate() {
        match writer.planned(archive_index) {
            None => {}
            Some(true) => writer.write(archive_index, &mut std::io::empty(), None, false)?,
            Some(false) => {
                let staged = staged_path(&staging, &entry.name)?;
                let Ok(metadata) = fs::symlink_metadata(&staged) else {
                    return Err(ToolError::Failed(format!(
                        "{} did not unpack {}",
                        tool.name(),
                        entry.name
                    )));
                };
                if metadata.file_type().is_symlink() {
                    // Like zip: a link becomes a regular file that holds the link target.
                    let target = fs::read_link(&staged).map_err(|error| error.to_string())?;
                    let target = target.to_string_lossy().into_owned();
                    writer.write(archive_index, &mut target.as_bytes(), None, false)?;
                } else if metadata.is_file() {
                    writer.move_into_place(archive_index, &staged, unix_mode(&metadata))?;
                } else {
                    return Err(ToolError::Fatal(format!(
                        "Unexpected entry in the RAR archive: {}",
                        entry.name
                    )));
                }
            }
        }
    }

    writer.commit();
    Ok(())
}

#[cfg(unix)]
fn unix_mode(metadata: &fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode())
}

#[cfg(not(unix))]
fn unix_mode(_metadata: &fs::Metadata) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_of_every_tool_are_read() {
        let unrar = "\
UNRAR 7.01 freeware      Copyright (c) 1993-2024 Alexander Roshal

Archive: /x/test.rar
Details: RAR 5

        Name: dir with space/a.txt
        Type: File
        Size: 20
       Flags: encrypted
        Name: dir with space
        Type: Directory
        Name: link
        Type: Unix symbolic link
      Target: a.txt
";
        assert_eq!(
            ToolKind::Unrar.parse(unrar),
            vec![
                Listed {
                    name: "dir with space/a.txt".into(),
                    is_dir: false,
                    size: 20,
                    encrypted: true
                },
                Listed {
                    is_dir: true,
                    ..Listed::new("dir with space")
                },
                Listed::new("link"),
            ]
        );

        let sevenz = "\
Path = /x/test.rar
Type = Rar5

----------
Path = dir/a b.txt
Folder = -
Size = 20
Encrypted = -

Path = dir
Folder = +
Size = 0
Encrypted = +
";
        assert_eq!(
            ToolKind::SevenZip.parse(sevenz),
            vec![
                Listed {
                    size: 20,
                    ..Listed::new("dir/a b.txt")
                },
                Listed {
                    is_dir: true,
                    encrypted: true,
                    ..Listed::new("dir")
                },
            ]
        );

        let bsdtar = "\
-rw-r--r--  0 0      0          20 Jun 26  2011 test file.txt
lrwxrwxrwx  0 0      0           0 Jun 24  2011 testlink -> test.txt
hrw-r--r--  0 user   group       0 Jun 24 12:00 hard link to test file.txt
drwxr-xr-x  0 0      0           0 Jun 26  2011 testdir
";
        assert_eq!(
            ToolKind::Bsdtar.parse(bsdtar),
            vec![
                Listed {
                    size: 20,
                    ..Listed::new("test file.txt")
                },
                Listed::new("testlink"),
                Listed::new("hard"),
                Listed {
                    is_dir: true,
                    ..Listed::new("testdir")
                },
            ]
        );
    }

    #[cfg(unix)]
    mod fake_tools {
        use super::super::*;
        use crate::archive::extract::RootFolder;
        use crate::archive::jobs::ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS;
        use std::os::unix::fs::PermissionsExt;

        /// A shell script that acts like unrar: `lt` prints `listing`, `x` runs `unpack` with
        /// `$out` set to the output folder.
        fn fake_unrar(folder: &Path, name: &str, listing: &str, unpack: &str) -> RarTool {
            let path = folder.join(name);
            let script = format!(
                "#!/bin/sh\nif [ \"$1\" = lt ]; then\ncat <<'LISTING'\n{listing}\nLISTING\nexit 0\nfi\nfor out; do :; done\n{unpack}\n"
            );
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            RarTool::new(path, ToolKind::Unrar)
        }

        fn options(root_folder: RootFolder) -> ExtractOptions<'static> {
            ExtractOptions {
                password: None,
                encoding: None,
                root_folder,
                conflict_resolutions: None,
                sink: None,
            }
        }

        fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
            let temp = tempfile::tempdir().unwrap();
            let archive = temp.path().join("test.rar");
            fs::write(&archive, b"Rar!\x1a\x07\x01\x00").unwrap();
            let tools = temp.path().join("tools");
            fs::create_dir(&tools).unwrap();
            (temp, archive, tools)
        }

        fn leftovers(folder: &Path) -> Vec<String> {
            fs::read_dir(folder)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.file_name().to_string_lossy().to_string())
                        .filter(|name| name.starts_with(".vela-rar-"))
                        .collect()
                })
                .unwrap_or_default()
        }

        const GOOD_LISTING: &str =
            "Name: top/a.txt\nType: File\nSize: 5\nName: top\nType: Directory";
        const GOOD_UNPACK: &str = "mkdir -p \"$out/top\" && printf alpha > \"$out/top/a.txt\"";

        #[test]
        fn unsafe_names_in_the_listing_stop_everything_before_unpacking() {
            let (temp, archive, tools) = setup();
            for (index, evil) in ["../escape.txt", "/tmp/escape.txt", "a/../../escape.txt"]
                .iter()
                .enumerate()
            {
                let tool = fake_unrar(
                    &tools,
                    &format!("unrar-{index}"),
                    &format!("Name: fine.txt\nType: File\nName: {evil}\nType: File"),
                    "printf x > \"$out/fine.txt\"",
                );
                let tools = [tool];
                let dest = temp.path().join(format!("dest-{index}"));
                assert!(plan_with(&tools, &archive, None).is_err(), "{evil}");
                assert!(extract_with(&tools, &archive, &dest, options(RootFolder::Keep)).is_err());
                assert!(!dest.exists(), "{evil}");
            }
        }

        #[test]
        fn conflict_plan_comes_from_the_listing_alone() {
            let (_temp, archive, tools) = setup();
            let tool = fake_unrar(&tools, "unrar", GOOD_LISTING, "exit 1");
            let entries = plan_with(&[tool], &archive, None).unwrap();
            let names: Vec<_> = entries
                .iter()
                .map(|entry| entry.relative_path.clone())
                .collect();
            assert_eq!(names, [PathBuf::from("top/a.txt"), PathBuf::from("top")]);
        }

        #[test]
        fn next_tool_is_tried_when_one_fails() {
            let (temp, archive, tools) = setup();
            let broken_listing = fake_unrar(&tools, "broken-list", "", "exit 1");
            let broken_unpack = fake_unrar(&tools, "broken-unpack", GOOD_LISTING, "exit 3");
            let missing_file =
                fake_unrar(&tools, "missing-file", GOOD_LISTING, "mkdir \"$out/top\"");
            let working = fake_unrar(&tools, "working", GOOD_LISTING, GOOD_UNPACK);

            let dest = temp.path().join("dest");
            let failing = [broken_listing, broken_unpack, missing_file];
            let error = extract_with(&failing, &archive, &dest, options(RootFolder::Strip));
            assert!(error.unwrap_err().contains("did not unpack"));
            assert!(!dest.exists());

            let mut all: Vec<RarTool> = failing.into_iter().collect();
            all.push(working);
            extract_with(&all, &archive, &dest, options(RootFolder::Strip)).unwrap();
            assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"alpha");
            assert!(leftovers(&dest).is_empty());

            // A second run finds the file and stops before unpacking.
            let error = extract_with(&all, &archive, &dest, options(RootFolder::Strip));
            assert_eq!(error.unwrap_err(), ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS);
            assert!(leftovers(&dest).is_empty());
        }

        #[test]
        fn encrypted_archives_get_their_own_message() {
            let (temp, archive, tools) = setup();
            let encrypted = fake_unrar(
                &tools,
                "unrar",
                "Name: a.txt\nType: File\nFlags: encrypted",
                GOOD_UNPACK,
            );
            let dest = temp.path().join("dest");
            let error = extract_with(&[encrypted], &archive, &dest, options(RootFolder::Keep));
            assert_eq!(error.unwrap_err(), ARCHIVE_ERROR_RAR_ENCRYPTED);
        }

        #[test]
        fn a_link_planted_by_the_tool_cannot_carry_files_out() {
            let (temp, archive, tools) = setup();
            let outside = temp.path().join("outside");
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("a.txt"), b"private").unwrap();
            let tool = fake_unrar(
                &tools,
                "unrar",
                GOOD_LISTING,
                &format!("ln -s '{}' \"$out/top\"", outside.display()),
            );

            let dest = temp.path().join("dest");
            let error = extract_with(&[tool], &archive, &dest, options(RootFolder::Keep));
            assert!(error.unwrap_err().contains("unsafe output path"));
            assert_eq!(fs::read(outside.join("a.txt")).unwrap(), b"private");
            assert!(!dest.exists());
        }

        #[test]
        fn staging_folder_is_private_and_next_to_the_files() {
            let temp = tempfile::tempdir().unwrap();
            let staging = create_staging_folder(temp.path()).unwrap();
            assert_eq!(staging.path().parent(), Some(temp.path()));
            let mode = fs::metadata(staging.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }
}
