// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod block_io;
pub mod browse;
pub mod compress;
pub mod encoding;
pub mod extract;
mod extract_output;
#[cfg(windows)]
pub(crate) use extract_output::is_windows_safe_name;
pub mod format;
#[cfg(test)]
mod format_tests;
pub mod jobs;
mod rar_archive;
pub mod rewrite;
mod sevenz_archive;
mod tar_archive;
