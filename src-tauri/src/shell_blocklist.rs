// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! File types whose Windows shell extensions can hang a program that loads them.
//! The SOLIDWORKS extension (`sldwinshellextu.dll`) hung Vela and also hangs other
//! file managers (Directory Opus, SmartFTP, TortoiseSVN): once it blocks, it can hold
//! the Windows loader lock and stop every thread of the process. For these files Vela
//! never loads shell extensions in its own process.

use std::path::Path;

const BLOCKED_EXTENSIONS: [&str; 7] = [
    "sldprt", "sldasm", "slddrw", "sldlfp", "slddrt", "sldblk", "sldstd",
];

pub fn has_blocked_shell_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            BLOCKED_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solidworks_files_are_blocked_in_any_case() {
        assert!(has_blocked_shell_extension(Path::new("I:/a/b.SLDDRW")));
        assert!(has_blocked_shell_extension(Path::new("C:/part.sldprt")));
        assert!(!has_blocked_shell_extension(Path::new("C:/doc.docx")));
        assert!(!has_blocked_shell_extension(Path::new("C:/folder")));
    }
}
