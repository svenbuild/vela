// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    // The build script runs on the host: ask Cargo for the OS of the build target.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for shared_input in ["../Cargo.toml", "../Cargo.lock", "../../.cargo/config.toml"] {
        println!("cargo:rerun-if-changed={shared_input}");
    }
    std::thread::scope(|scope| {
        scope.spawn(|| {
            build_helper_artifact(&HelperArtifact {
                package: "vela-maintenance",
                target_subdirectory: "update-helper",
                file_name: "vela-maintenance.exe",
                static_crt: true,
                watched_paths: &["../update-helper/src", "../update-helper/Cargo.toml"],
            })
        });
        scope.spawn(|| {
            build_helper_artifact(&HelperArtifact {
                package: "vela-launcher",
                target_subdirectory: "default-file-manager-launcher",
                file_name: "vela-launcher.exe",
                static_crt: false,
                watched_paths: &[
                    "../default-file-manager-common/src/lib.rs",
                    "../default-file-manager-common/Cargo.toml",
                    "../default-file-manager-launcher/src/main.rs",
                    "../default-file-manager-launcher/Cargo.toml",
                ],
            })
        });
        scope.spawn(|| {
            build_helper_artifact(&HelperArtifact {
                package: "vela-dialog",
                target_subdirectory: "file-dialog-dll",
                file_name: "vela_dialog.dll",
                static_crt: true,
                watched_paths: &[
                    "../file-dialog-common/src",
                    "../file-dialog-common/Cargo.toml",
                    "../file-dialog-dll/src",
                    "../file-dialog-dll/build.rs",
                    "../file-dialog-dll/Cargo.toml",
                ],
            })
        });
    });
}

/// A program of its own that the app embeds and writes out at runtime. It is built into a
/// separate target directory: building it into the app's own would deadlock on the build lock.
struct HelperArtifact {
    package: &'static str,
    target_subdirectory: &'static str,
    file_name: &'static str,
    /// Loaded into other apps, some of which ship no Visual C++ runtime: it must not import
    /// VCRUNTIME140.dll.
    static_crt: bool,
    watched_paths: &'static [&'static str],
}

fn build_helper_artifact(artifact: &HelperArtifact) {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_dir = manifest_dir.parent().expect("workspace directory");
    let target = std::env::var("TARGET").expect("TARGET");
    let profile = std::env::var("PROFILE").expect("PROFILE");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let target_dir = helper_target_directory(workspace_dir, artifact.target_subdirectory);
    let source = target_dir
        .join(&target)
        .join(&profile)
        .join(artifact.file_name);
    let destination = out_dir.join(artifact.file_name);

    for watched_path in artifact.watched_paths {
        println!("cargo:rerun-if-changed={watched_path}");
    }

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut command = Command::new(cargo);
    command
        .current_dir(workspace_dir)
        .env("CARGO_TARGET_DIR", &target_dir)
        .args([
            "build",
            "--locked",
            "-p",
            artifact.package,
            "--target",
            target.as_str(),
        ]);

    if artifact.static_crt {
        let mut rustflags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
        if !rustflags.is_empty() {
            rustflags.push('\x1f');
        }
        rustflags.push_str("-Ctarget-feature=+crt-static");
        command.env("CARGO_ENCODED_RUSTFLAGS", rustflags);
    }

    match profile.as_str() {
        "debug" => {}
        "release" => {
            command.arg("--release");
        }
        _ => {
            command.args(["--profile", profile.as_str()]);
        }
    }

    let status = command
        .status()
        .unwrap_or_else(|error| panic!("failed to build {}: {error}", artifact.package));

    if !status.success() {
        panic!("{} build failed", artifact.package);
    }

    if !source.is_file() {
        panic!(
            "Expected {} at {} after build",
            artifact.file_name,
            source.display()
        );
    }

    std::fs::copy(&source, &destination).unwrap_or_else(|error| {
        panic!(
            "Failed to copy {} from {} to {}: {error}",
            artifact.file_name,
            source.display(),
            destination.display()
        );
    });
}

fn helper_target_directory(workspace_dir: &Path, subdirectory: &str) -> PathBuf {
    workspace_dir.join("target").join(subdirectory)
}
