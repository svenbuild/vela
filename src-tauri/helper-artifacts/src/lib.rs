// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! The Windows helper programs that Vela writes out at runtime. A crate of its own with no
//! dependencies, so its build script starts right away and builds them while the app's
//! dependencies compile.

#[cfg(windows)]
pub const UPDATE_HELPER_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vela-maintenance.exe"));

#[cfg(windows)]
pub const LAUNCHER_EXECUTABLE_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vela-launcher.exe"));

#[cfg(windows)]
pub const DIALOG_DLL_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vela_dialog.dll"));
