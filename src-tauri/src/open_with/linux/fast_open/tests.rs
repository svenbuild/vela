// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::*;
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::time::{Duration, Instant};

fn search_with(changes: &[(&str, &str)]) -> bool {
    xdg_open_searches_the_app(|name| {
        let normal = [
            ("XDG_CURRENT_DESKTOP", "Hyprland"),
            ("DESKTOP_SESSION", "hyprland"),
            ("WAYLAND_DISPLAY", "wayland-1"),
        ];
        let mut values = changes.iter().chain(&normal);
        let value = values.find(|(variable, _)| *variable == name);
        value
            .map(|(_, value)| value.to_string())
            .unwrap_or_default()
    })
}

#[test]
fn only_an_unknown_wayland_desktop_skips_xdg_open() {
    assert!(search_with(&[]));
    for desktop in ["sway", "sway:wlroots", "niri"] {
        assert!(
            search_with(&[("XDG_CURRENT_DESKTOP", desktop)]),
            "{desktop}"
        );
    }
    for change in [
        ("XDG_CURRENT_DESKTOP", ""),
        ("XDG_CURRENT_DESKTOP", "KDE"),
        ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
        ("XDG_CURRENT_DESKTOP", "GNOME-Flashback:GNOME"),
        ("XDG_CURRENT_DESKTOP", "X-Cinnamon"),
        ("DESKTOP_SESSION", "gnome"),
        ("DESKTOP_SESSION", "Lubuntu"),
        ("DESKTOP_SESSION", "Xfce Session"),
        ("DE", "kde"),
        ("DESKTOP", "Enlightenment-0.17.0"),
        ("GNOME_DESKTOP_SESSION_ID", "this-is-deprecated"),
        ("KDE_FULL_SESSION", "true"),
        ("LXQT_SESSION_CONFIG", "session"),
        ("MATE_DESKTOP_SESSION_ID", "this-is-deprecated"),
        ("NIXOS_XDG_OPEN_USE_PORTAL", "1"),
        ("WAYLAND_DISPLAY", ""),
        ("BROWSER", "firefox:xdg-open"),
    ] {
        assert!(!search_with(&[change]), "{change:?}");
    }

    let runtime = tempfile::tempdir().unwrap();
    fs::write(runtime.path().join("flatpak-info"), "").unwrap();
    assert!(!search_with(&[(
        "XDG_RUNTIME_DIR",
        runtime.path().to_str().unwrap()
    )]));
}

#[test]
fn only_readable_files_with_a_normal_path_skip_xdg_open() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().canonicalize().unwrap();
    let file = folder.join("ü 50% #1.pdf");
    fs::write(&file, "%PDF-1.4").unwrap();
    assert!(is_plain_local_file(&file));

    symlink(&file, folder.join("link")).unwrap();
    symlink(&folder, folder.join("folder-link")).unwrap();
    fs::write(folder.join("back\\slash"), "a").unwrap();
    fs::write(folder.join("new\nline"), "a").unwrap();
    let pipe = std::ffi::CString::new(folder.join("pipe").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let name = file.file_name().unwrap();
    for path in [
        folder.clone(),
        folder.join("missing"),
        folder.join("link"),
        folder.join("folder-link").join(name),
        folder.join("folder-link/..").join(name),
        folder.join(".").join("./").join(name).join(""),
        PathBuf::from(format!("{}//{}", folder.display(), name.to_str().unwrap())),
        folder.join("back\\slash"),
        folder.join("new\nline"),
        folder.join("pipe"),
        PathBuf::from("Cargo.toml"),
        PathBuf::from("/dev/null"),
    ] {
        assert!(!is_plain_local_file(&path), "{path:?}");
    }

    fs::set_permissions(&file, fs::Permissions::from_mode(0)).unwrap();
    // Root reads it anyway.
    assert_eq!(is_plain_local_file(&file), fs::File::open(&file).is_ok());
}

fn exec_words(desktop_file: &str) -> Option<Vec<String>> {
    let command = exec_command(desktop_file, Path::new("/a b"))?;
    let words = [command.get_program()]
        .into_iter()
        .chain(command.get_args());
    Some(
        words
            .map(|word| word.to_str().unwrap().to_string())
            .collect(),
    )
}

#[test]
fn exec_lines_with_anything_special_are_left_to_xdg_open() {
    let entry = |exec: &str| format!("[Desktop Entry]\nName=App\nExec={exec}\n");
    let words = |exec| exec_words(&entry(exec));
    assert_eq!(words("app %U").unwrap(), ["app", "/a b"]);
    assert_eq!(
        words("env A=1 app  --x=y @@u %f @@").unwrap(),
        ["env", "A=1", "app", "--x=y", "@@u", "/a b", "@@"]
    );
    for exec in [
        "",
        "app",
        "app \"%f\"",
        "app --file=%f",
        "app %i %f",
        "app %c %f",
        "app %k %f",
        "app %% %f",
        "app a\\ b %f",
        "app $HOME %f",
        "app * %f",
        "A=1 app %f",
        "app %f\r",
    ] {
        assert_eq!(words(exec), None, "{exec}");
    }

    let action = "[Desktop Action new]\nExec=other\n";
    assert!(exec_words(&format!("{}{action}", entry("app %f"))).is_some());
    assert_eq!(exec_words(&format!("{action}{}", entry("app %f"))), None);
    assert_eq!(exec_words(&format!("{}Exec=b %f\n", entry("app %f"))), None);
    assert_eq!(exec_words("[Desktop Entry]\nExec=app %f"), None);
}

#[test]
fn reads_the_lists_of_default_apps_like_xdg_mime() {
    let list = "text/plain=no.desktop\n[Added Associations]\ntext/plain=no.desktop\n\
        [Default Applications]\n text/plain=no.desktop\ntext/plain=a.desktop;b.desktop\n\
        text/plain=no.desktop\nimage/png=\n";
    assert_eq!(chosen_apps(list, "text/plain="), "a.desktop;b.desktop");
    assert_eq!(chosen_apps(list, "image/png="), "");
    assert_eq!(chosen_apps(list, "text/html="), "");
    assert_eq!(first_app("a.desktop;b.desktop").unwrap(), "a.desktop");
    for apps in [
        "",
        ";a.desktop",
        "a b.desktop",
        "a.desktop\r",
        "../a.desktop",
    ] {
        assert_eq!(first_app(apps), None, "{apps:?}");
    }
    assert!(grep_finds("x-a/b-c=app.desktop", "a/b.c="));
    assert!(!grep_finds("a/b-cd=app.desktop", "a/b.c="));
}

// The tests below need xdg-open and are run by scripts/perf/open-file.sh.

fn zip_of(names: &[&str]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for name in names {
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file(*name, options).unwrap();
        archive.write_all(b"<xml/>").unwrap();
    }
    archive.finish().unwrap().into_inner()
}

/// Everyday files, files whose name and content disagree, and names that shells like to change.
fn write_samples(folder: &Path) -> Vec<PathBuf> {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0".as_slice();
    let jpeg = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0".as_slice();
    let pdf = b"%PDF-1.7\n1 0 obj\n".as_slice();
    let mp4 = b"\0\0\0\x20ftypisom\0\0\x02\0isomiso2avc1mp41".as_slice();
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n".as_slice();
    let html = b"<!DOCTYPE html>\n<html><body>a</body></html>\n".as_slice();
    let elf = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x03\0\x3e\0\x01\0\0\0".as_slice();
    let text = b"One line of text.\n".as_slice();
    let zip = zip_of(&["a.txt"]);
    let office = |part| zip_of(&["[Content_Types].xml", "_rels/.rels", part]);
    let (docx, xlsx) = (office("word/document.xml"), office("xl/workbook.xml"));
    let pptx = office("ppt/presentation.xml");
    let samples: [(&str, &[u8]); 70] = [
        ("everyday.pdf", pdf),
        ("everyday.docx", &docx),
        ("everyday.xlsx", &xlsx),
        ("everyday.pptx", &pptx),
        ("everyday.png", png),
        ("everyday.jpg", jpeg),
        ("everyday.mp4", mp4),
        ("everyday.zip", &zip),
        ("everyday.txt", text),
        ("everyday.md", b"# Title\n\nText\n"),
        ("photo.jpeg", jpeg),
        ("UPPER.PDF", pdf),
        ("picture.gif", b"GIF89a\x01\0\x01\0\0\0\0"),
        ("picture.webp", b"RIFF\x24\0\0\0WEBPVP8 \x18\0\0\0"),
        ("picture.bmp", b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0"),
        ("picture.svg", svg),
        ("film.mkv", b"\x1a\x45\xdf\xa3\x93\x42\x82\x88matroska"),
        ("film.webm", b"\x1a\x45\xdf\xa3\x93\x42\x82\x84webm"),
        ("film.mov", b"\0\0\0\x14ftypqt  \0\0\0\0qt  "),
        ("film.avi", b"RIFF\x24\0\0\0AVI LIST"),
        ("song.mp3", b"ID3\x03\0\0\0\0\0\0\xff\xfb\x90\0"),
        ("song.flac", b"fLaC\0\0\0\x22"),
        ("song.ogg", b"OggS\0\x02\0\0\0\0\0\0\0\0\x01vorbis"),
        ("song.wav", b"RIFF\x24\0\0\0WAVEfmt "),
        ("table.csv", b"a,b\n1,2\n"),
        ("data.json", b"{\"a\": 1}\n"),
        ("data.xml", b"<?xml version=\"1.0\"?>\n<a/>\n"),
        ("data.yaml", b"a: 1\n"),
        ("data.toml", b"a = 1\n"),
        ("settings.ini", b"[a]\nb=1\n"),
        ("program.log", text),
        ("page.html", html),
        ("code.py", b"import os\n"),
        ("code.rs", b"fn main() {}\n"),
        ("code.c", b"#include <stdio.h>\nint main() {}\n"),
        ("code.js", b"const a = 1\n"),
        ("run.sh", b"#!/bin/sh\ntrue\n"),
        ("old.doc", b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1\0\0\0\0"),
        ("letter.odt", &zip),
        ("letter.rtf", b"{\\rtf1 a}"),
        ("book.epub", &zip),
        ("package.tar.gz", b"\x1f\x8b\x08\0\0\0\0\0\0\x03"),
        ("package.7z", b"7z\xbc\xaf\x27\x1c\0\x04"),
        ("package.iso", b"\0\0\0\0"),
        ("font.ttf", b"\0\x01\0\0\0\x0c"),
        ("app.desktop", b"[Desktop Entry]\nName=a\n"),
        ("svg inside.pdf", svg),
        ("html inside.md", html),
        ("png inside.txt", png),
        ("docx inside.zip", &docx),
        ("text inside.png", text),
        ("jpeg inside.png", jpeg),
        ("pdf without extension", pdf),
        ("text without extension", text),
        ("program", elf),
        ("empty.txt", b""),
        ("empty", b""),
        ("unknown.qqq", b"\0\x01\x02\x03"),
        (".hidden", text),
        ("ä ö ü ß 日本.pdf", pdf),
        ("50% off %f %U #1?.pdf", pdf),
        ("a&b;c|d>e.pdf", pdf),
        ("it's \"quoted\".pdf", pdf),
        ("$HOME `id` $(id).pdf", pdf),
        ("* [a-z] {a,b} !.pdf", pdf),
        ("-n.pdf", pdf),
        ("~.pdf", pdf),
        ("  two  spaces  .pdf ", pdf),
        ("a=b:c.pdf", pdf),
        ("file:x.pdf", pdf),
    ];
    let write = |(name, content): (&str, &[u8])| {
        let path = folder.join(name);
        fs::write(&path, content).unwrap();
        path
    };
    samples.into_iter().map(write).collect()
}

/// Every start of a stub app writes one file: program, arguments, folder and environment.
fn take_starts(starts: &Path) -> Vec<String> {
    let files = fs::read_dir(starts).unwrap().flatten();
    let mut found: Vec<String> = files
        .map(|file| {
            let bytes = fs::read(file.path()).unwrap();
            fs::remove_file(file.path()).unwrap();
            let text = String::from_utf8(bytes).unwrap();
            // Every shell sets these for its children.
            let set_by_shells = ["_=", "SHLVL=", "PWD=", "OLDPWD="];
            let mut parts: Vec<&str> = text
                .split('\0')
                .filter(|part| !set_by_shells.iter().any(|name| part.starts_with(name)))
                .collect();
            let environment = parts.iter().position(|part| *part == "ENV").unwrap();
            parts[environment..].sort();
            parts.join("\n")
        })
        .collect();
    found.sort();
    found
}

/// A private home with the stub apps "viewer" and "editor" and nothing else that could start: no
/// real app and no browser. Changes the environment of the process.
struct StubApps {
    config: PathBuf,
    data: PathBuf,
    starts: PathBuf,
    samples: Vec<PathBuf>,
    pdf: PathBuf,
}

fn use_stub_apps(temp: &tempfile::TempDir) -> StubApps {
    let root = temp.path().canonicalize().unwrap();
    let folder = |name: &str| {
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (files, starts, programs) = (folder("files"), folder("starts"), folder("bin"));
    let (config, user_data, data) = (folder("config"), folder("user"), folder("data"));
    folder("user/applications");
    let system_apps = folder("data/applications");

    let mime_database = directories("XDG_DATA_HOME", "", "XDG_DATA_DIRS", "/usr/share")
        .into_iter()
        .map(|folder| folder.join("mime"))
        .find(|folder| folder.join("globs").exists());
    if let Some(database) = mime_database {
        symlink(database, data.join("mime")).unwrap();
    }
    for program in [
        "xdg-open",
        "xdg-mime",
        "mimetype",
        "file",
        "sh",
        "bash",
        "env",
        "cat",
        "mv",
        "grep",
        "sed",
        "awk",
        "cut",
        "head",
        "tr",
        "basename",
        "realpath",
        "uname",
        "dbus-send",
    ] {
        if let Some(path) = find_in_path(program) {
            symlink(path, programs.join(program)).unwrap();
        }
    }
    for name in ["viewer", "editor", "stub-browser"] {
        let script = format!(
            "#!/bin/sh\n{{ printf '%s\\0' {name} \"$@\" \"$(pwd)\" ENV; env -0; }} \
             >\"{0}/$$\"\nmv \"{0}/$$\" \"{1}/$$\"\n",
            root.display(),
            starts.display()
        );
        let path = programs.join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    for name in [
        "KDE_FULL_SESSION",
        "DESKTOP_SESSION",
        "XDG_MENU_PREFIX",
        "DE",
    ] {
        env::remove_var(name);
    }
    for (name, value) in [
        ("PATH", programs.to_str().unwrap()),
        ("HOME", root.to_str().unwrap()),
        ("XDG_CONFIG_HOME", config.to_str().unwrap()),
        ("XDG_CONFIG_DIRS", config.to_str().unwrap()),
        ("XDG_DATA_HOME", user_data.to_str().unwrap()),
        ("XDG_DATA_DIRS", data.to_str().unwrap()),
        ("XDG_CURRENT_DESKTOP", "Hyprland"),
        ("WAYLAND_DISPLAY", "no-display"),
        ("BROWSER", "stub-browser"),
        ("DESKTOP_STARTUP_ID", "startup 1"),
        ("XDG_ACTIVATION_TOKEN", "token 1"),
    ] {
        env::set_var(name, value);
    }
    env::remove_var("DISPLAY");

    write_app(&system_apps, "viewer.desktop", "Exec=viewer --new %U");
    write_app(&system_apps, "editor.desktop", "Exec=editor %F --end");
    let types = |app: &str, types: &[&str]| {
        let lines = types.iter().map(|mime_type| format!("{mime_type}={app}\n"));
        lines.collect::<String>()
    };
    let chosen = types(
        "viewer.desktop",
        &[
            "application/pdf",
            "image/png",
            "image/jpeg",
            "image/svg+xml",
            "video/mp4",
        ],
    ) + &types(
        "editor.desktop;viewer.desktop",
        &["application/zip", "text/html"],
    );
    fs::write(
        config.join("mimeapps.list"),
        format!("[Default Applications]\n{chosen}"),
    )
    .unwrap();
    let office = "application/vnd.openxmlformats-officedocument";
    let cache = types(
        "editor.desktop;viewer.desktop;",
        &[
            "application/json",
            "text/markdown",
            "text/plain",
            &format!("{office}.presentationml.presentation"),
            &format!("{office}.spreadsheetml.sheet"),
            &format!("{office}.wordprocessingml.document"),
        ],
    );
    fs::write(
        system_apps.join("mimeinfo.cache"),
        format!("[MIME Cache]\n{cache}"),
    )
    .unwrap();

    StubApps {
        config,
        data: user_data,
        starts,
        samples: write_samples(&files),
        pdf: files.join("ä ö ü ß 日本.pdf"),
    }
}

fn write_app(folder: &Path, name: &str, lines: &str) {
    let text = format!("[Desktop Entry]\nType=Application\nName=A b\nIcon=i\n{lines}\n");
    fs::write(folder.join(name), text).unwrap();
}

#[test]
#[ignore = "started by scripts/perf/open-file.sh"]
fn starts_the_same_app_as_xdg_open() {
    let temp = tempfile::tempdir().unwrap();
    let StubApps {
        config,
        data,
        starts,
        samples,
        pdf,
    } = use_stub_apps(&temp);
    let user_apps = data.join("applications");
    let default_list = fs::read_to_string(config.join("mimeapps.list")).unwrap();

    let mut compared = 0;
    // Whether the fast way was taken; then xdg-open must have started the same.
    let mut same = |path: &Path| {
        let Some(mut child) = default_app_command(path).and_then(|mut app| app.spawn().ok()) else {
            assert_eq!(take_starts(&starts), [""; 0]);
            return false;
        };
        child.wait().unwrap();
        let fast = take_starts(&starts);
        Command::new("xdg-open").arg(path).output().unwrap();
        assert_eq!(fast.len(), 1, "{path:?}");
        assert_eq!(fast, take_starts(&starts), "{path:?}");
        compared += 1;
        true
    };

    for path in &samples {
        let taken = same(path);
        println!("{:<8} {path:?}", if taken { "fast" } else { "xdg-open" });
        let name = path.file_name().unwrap().to_str().unwrap();
        // `file` does not know every Office file.
        assert!(
            taken || !name.starts_with("everyday") || name.ends_with('x'),
            "{name}"
        );
    }

    for lines in [
        "Exec=viewer %f",
        "Exec=viewer %F",
        "Exec=viewer %u",
        "Exec= viewer   -a  --b=c %U  d ",
        "Exec=viewer %f %f",
        "Exec=viewer -n %f",
        "Exec=env A=1 B= viewer %F",
        "Exec=viewer %f\nDBusActivatable=true",
        "Exec=viewer %f\nTryExec=missing",
        "Exec=viewer %f\nPath=/",
        "Exec=viewer %f\nTerminal=true",
        "Exec=viewer %f\nHidden=true",
        "Exec=viewer %f\n[Desktop Action a]\nExec=missing",
    ] {
        write_app(&user_apps, "viewer.desktop", lines);
        assert!(same(&pdf), "{lines}");
    }
    for lines in [
        "Exec=missing %f",
        "Exec=viewer",
        "Exec=viewer \"%f\"",
        "Exec=viewer --file=%f",
        "Exec=viewer %i %f",
        "Exec=viewer %c %f",
        "Exec=viewer %k %f",
    ] {
        write_app(&user_apps, "viewer.desktop", lines);
        assert!(!same(&pdf), "{lines}");
    }
    fs::remove_file(user_apps.join("viewer.desktop")).unwrap();
    assert!(same(&pdf));

    // Apps in subfolders, and lists only for this desktop.
    let subfolder = user_apps.join("kde4");
    fs::create_dir(&subfolder).unwrap();
    write_app(&subfolder, "viewer.desktop", "Exec=editor %f");
    assert!(!same(&pdf));
    fs::write(
        config.join("mimeapps.list"),
        default_list.replace("viewer", "kde4-viewer"),
    )
    .unwrap();
    assert!(!same(&pdf));
    fs::remove_dir_all(&subfolder).unwrap();
    fs::write(
        config.join("mimeapps.list"),
        default_list.replace("viewer", "gone"),
    )
    .unwrap();
    assert!(!same(&pdf));
    fs::write(config.join("mimeapps.list"), &default_list).unwrap();
    let own_list = config.join("hyprland-mimeapps.list");
    fs::write(&own_list, default_list.replace("viewer", "editor")).unwrap();
    assert!(same(&pdf));
    fs::remove_file(own_list).unwrap();
    println!("{compared} starts compared");
}

#[test]
#[ignore = "started by scripts/perf/open-file.sh"]
fn time_until_the_app_runs() {
    let temp = tempfile::tempdir().unwrap();
    let StubApps { starts, pdf, .. } = use_stub_apps(&temp);
    let mut times = [Vec::new(), Vec::new()];
    for _ in 0..15 {
        for (way, times) in times.iter_mut().enumerate() {
            let start = Instant::now();
            if way == 0 {
                let paths = [pdf.to_str().unwrap().to_string()];
                assert!(crate::open_with::linux::open_paths_with_default_apps(&paths).success);
            } else {
                Command::new("xdg-open").arg(&pdf).spawn().unwrap();
            }
            while fs::read_dir(&starts).unwrap().next().is_none() {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_micros(200));
            }
            times.push(start.elapsed());
            std::thread::sleep(Duration::from_millis(50));
            take_starts(&starts);
        }
    }
    for (name, mut times) in ["fast", "xdg-open"].into_iter().zip(times) {
        times.sort();
        println!("{name}: {:.1?} until the app runs (median of 15)", times[7]);
    }
}

/// Reads the apps and lists of this computer and starts nothing: a copy of xdg-open prints the
/// command instead.
#[test]
#[ignore = "started by scripts/perf/open-file.sh"]
fn finds_the_same_app_as_xdg_open_on_this_computer() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let original = fs::read_to_string(find_in_path("xdg-open").unwrap()).unwrap();
    let copy: String = original
        .replace("run-mailcap", "not-installed")
        .replace("mimeopen", "not-installed")
        .lines()
        .map(|line| {
            let line = if line.trim_end().ends_with("env \"$command\" \"$@\"") {
                "printf '%s\\0' \"$command\" \"$@\""
            } else if line.trim() == "open_envvar \"$1\"" {
                "exit 9"
            } else {
                line
            };
            format!("{line}\n")
        })
        .collect();
    assert_eq!(copy.matches("printf '%s\\0' \"$command\"").count(), 1);
    assert!(copy.matches("exit 9").count() >= 2);
    let copy_path = root.join("xdg-open-print");
    fs::write(&copy_path, copy).unwrap();
    assert!(xdg_open_searches_the_app(
        |name| env::var(name).unwrap_or_default()
    ));

    let samples = write_samples(&root);
    let is_fast_file = |path: &PathBuf| {
        // Without the program the start fails, and xdg-open gets the file as well.
        let command = default_app_command(path)
            .filter(|app| find_in_path(app.get_program().to_str().unwrap()).is_some());
        let app = command
            .as_ref()
            .map(|app| app.get_program().to_string_lossy().into_owned());
        println!(
            "{:<40} {path:?}",
            app.as_deref().unwrap_or("- left to xdg-open")
        );
        let Some(command) = command else { return false };
        let words = [command.get_program()]
            .into_iter()
            .chain(command.get_args());
        let fast: String = words
            .map(|word| format!("{}\0", word.to_str().unwrap()))
            .collect();
        let printed = Command::new("sh")
            .arg(&copy_path)
            .arg(path)
            .output()
            .unwrap();
        assert_eq!(fast, String::from_utf8(printed.stdout).unwrap(), "{path:?}");
        true
    };
    let fast_files = samples.par_iter().filter(|path| is_fast_file(path)).count();
    println!("{fast_files} of {} files: same command", samples.len());
}

/// One copy of xdg-mime answers for all types, to start fewer programs.
#[test]
#[ignore = "started by scripts/perf/open-file.sh"]
fn finds_the_same_default_apps_as_xdg_mime_on_this_computer() {
    let original = fs::read_to_string(find_in_path("xdg-mime").unwrap()).unwrap();
    let start = "\n[ x\"$1\" != x\"\" ] || exit_failure_syntax\n";
    let (functions, _) = original.split_once(start).unwrap();
    let ask_all = "for t in \"$@\"; do echo \"$t=$(defapp_generic \"$t\")\"; done";
    let script = format!("{functions}\n{ask_all}\n");

    // The script starts several programs for every folder, also for a missing one.
    for (variable, subfolder) in [("XDG_CONFIG_DIRS", ""), ("XDG_DATA_DIRS", "applications")] {
        let folders = env::var(variable).unwrap_or_default();
        let exists = |folder: &&str| Path::new(folder).join(subfolder).exists();
        let existing: Vec<&str> = folders.split(':').filter(exists).collect();
        env::set_var(variable, existing.join(":"));
    }

    let mut types = BTreeSet::new();
    let config_folders = directories("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg");
    for folder in config_folders.into_iter().chain(application_folders()) {
        for list in ["mimeapps.list", "mimeinfo.cache"] {
            let content = fs::read_to_string(folder.join(list)).unwrap_or_default();
            let keys = content.lines().filter_map(|line| line.split_once('='));
            let mime_types = keys.map(|(mime_type, _)| mime_type.to_string());
            // No file has a type like text/*.
            types.extend(mime_types.filter(|name| {
                is_made_of(name, "/.-+_") && !name.starts_with("x-scheme-handler/")
            }));
        }
    }
    let is_startable = |app: &str| {
        let desktop_file = desktop_file(app).and_then(|path| fs::read_to_string(path).ok());
        desktop_file
            .and_then(|desktop_file| exec_command(&desktop_file, Path::new("/a")))
            .is_some_and(|app| find_in_path(app.get_program().to_str().unwrap()).is_some())
    };
    let fast: Vec<String> = types
        .iter()
        .filter_map(|mime_type| {
            let app = default_app(mime_type).filter(|app| is_startable(app));
            if app.is_none() {
                println!("left to xdg-open: {mime_type}");
            }
            Some(format!("{mime_type}={}", app?))
        })
        .collect();
    fast.par_chunks(20).for_each(|expected| {
        let names = expected.iter().map(|line| line.split_once('=').unwrap().0);
        let mut command = Command::new("bash");
        let output = command
            .args(["-c", &script, "sh"])
            .args(names)
            .output()
            .unwrap();
        let answers = String::from_utf8(output.stdout).unwrap();
        assert_eq!(expected, answers.lines().collect::<Vec<_>>());
    });
    let fast_types = fast.len();
    println!("{fast_types} of {} types: same app", types.len());
}
