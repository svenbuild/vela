// SPDX-License-Identifier: GPL-3.0-or-later

use super::{check_cancel, source_stamp, start_progress_item, ACTIVE_PROGRESS};
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct CopyVerification {
    pub(crate) active: AtomicBool,
    pub(crate) bytes_done: AtomicU64,
    pub(crate) entries_done: AtomicU64,
}

pub(super) enum CopiedKind {
    File,
    Link,
    Directory,
}

pub(super) fn verified_entries() -> Option<u64> {
    ACTIVE_PROGRESS.with_borrow(|job| {
        job.as_ref()?
            .verification
            .as_ref()
            .map(|check| check.entries_done.load(Ordering::Relaxed))
    })
}

pub(super) fn verify_entry(source: &Path, dest: &Path, kind: CopiedKind) -> Result<(), String> {
    ACTIVE_PROGRESS.with_borrow(|job| {
        let Some(check) = job.as_ref().and_then(|job| job.verification.as_ref()) else {
            return Ok(());
        };
        start_progress_item(source);
        check_cancel()?;
        check.active.store(true, Ordering::Relaxed);
        let comparison = compare(source, dest, kind, check);
        check.active.store(false, Ordering::Relaxed);
        check_cancel()?;
        comparison.map_err(|error| {
            format!(
                "Copy verification failed for {} -> {}: {error}",
                source.display(),
                dest.display()
            )
        })?;
        check.entries_done.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
}

fn compare(
    source: &Path,
    dest: &Path,
    kind: CopiedKind,
    check: &CopyVerification,
) -> io::Result<()> {
    let target = fs::symlink_metadata(dest)?;
    match kind {
        CopiedKind::Link => {
            if target.is_symlink()
                && fs::read_link(source)?.as_os_str() == fs::read_link(dest)?.as_os_str()
            {
                return Ok(());
            }
            Err(io::Error::other("link targets differ"))
        }
        CopiedKind::Directory => {
            if target.is_dir() && fs::metadata(source)?.is_dir() {
                return Ok(());
            }
            Err(io::Error::other("expected a directory"))
        }
        CopiedKind::File => compare_files(source, dest, &target, |bytes| {
            check.bytes_done.fetch_add(bytes as u64, Ordering::Relaxed);
            check_cancel().map_err(io::Error::other)
        }),
    }
}

fn compare_files(
    source: &Path,
    dest: &Path,
    target: &fs::Metadata,
    mut on_chunk: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<()> {
    if !target.is_file() || !fs::metadata(source)?.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    let stamps = || source_stamp(source).ok().zip(source_stamp(dest).ok());
    let before = stamps().ok_or_else(|| io::Error::other("the files cannot be checked"))?;
    let mut original = fs::File::open(source)?;
    // Surface delayed write errors before comparing the contents. Windows needs write
    // access for FlushFileBuffers. A read-only copy can still be compared byte for byte.
    #[cfg(windows)]
    let mut copy = fs::OpenOptions::new()
        .read(true)
        .write(!target.permissions().readonly())
        .open(dest)?;
    #[cfg(not(windows))]
    let mut copy = fs::File::open(dest)?;
    if !cfg!(windows) || !target.permissions().readonly() {
        copy.sync_all()?;
    }
    let size = original.metadata()?.len();
    if size != copy.metadata()?.len() {
        return Err(io::Error::other("file sizes differ"));
    }
    let chunk = size.clamp(1, 256 * 1024) as usize;
    let mut original_bytes = vec![0; chunk];
    let mut copy_bytes = vec![0; chunk];
    loop {
        let n = original.read(&mut original_bytes)?;
        if n == 0 {
            if copy.read(&mut copy_bytes[..1])? != 0 {
                return Err(io::Error::other("file sizes differ"));
            }
            if stamps() != Some(before) {
                return Err(io::Error::other("a file changed during verification"));
            }
            return Ok(());
        }
        copy.read_exact(&mut copy_bytes[..n])?;
        if original_bytes[..n] != copy_bytes[..n] {
            return Err(io::Error::other("file contents differ"));
        }
        on_chunk(n)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_operations::{CancelScope, JobProgress, ProgressScope, CANCELLED_MESSAGE};
    use std::sync::Arc;
    use tempfile::tempdir;

    #[test]
    fn verified_copy_reopens_the_paths_and_reports_mismatch_and_read_errors() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("original.bin");
        let dest = dir.path().join("copy.bin");
        let bytes = vec![17; 300_000];
        fs::write(&source, &bytes).unwrap();
        fs::copy(&source, &dest).unwrap();
        let job = Arc::new(JobProgress {
            verification: Some(Default::default()),
            ..Default::default()
        });
        let _scope = ProgressScope::enter(job.clone());
        verify_entry(&source, &dest, CopiedKind::File).unwrap();
        assert_eq!(verified_entries(), Some(1));
        assert_eq!(
            job.verification
                .as_ref()
                .unwrap()
                .bytes_done
                .load(Ordering::Relaxed),
            bytes.len() as u64
        );

        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        for data in [&changed[..], &changed[..10]] {
            fs::write(&dest, data).unwrap();
            let error = verify_entry(&source, &dest, CopiedKind::File).unwrap_err();
            assert!(
                error.contains(&*source.to_string_lossy())
                    && error.contains(&*dest.to_string_lossy())
            );
            assert_eq!(fs::read(&dest).unwrap(), data);
            assert_eq!(fs::read(&source).unwrap(), bytes);
        }
        fs::remove_file(&dest).unwrap();
        assert!(verify_entry(&source, &dest, CopiedKind::File).is_err());
        assert_eq!(verified_entries(), Some(1));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn verified_copy_fails_when_the_server_does_not_answer() {
        let dir = tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (source, dest) = (root.join("source"), root.join("copy"));
        fs::write(&source, b"text").unwrap();
        fs::copy(&source, &dest).unwrap();
        let target = fs::metadata(&dest).unwrap();
        compare_files(&source, &dest, &target, |_| Ok(())).unwrap();
        crate::utils::SERVERS_AWAY.lock().unwrap().push(root);
        assert!(compare_files(&source, &dest, &target, |_| Ok(())).is_err());
    }

    #[test]
    fn verified_copy_detects_a_replaced_target_while_its_old_handle_is_open() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("target");
        let contents = vec![4; 512 * 1024];
        fs::write(&source, &contents).unwrap();
        fs::copy(&source, &dest).unwrap();
        let mut replaced = false;
        let result = compare_files(&source, &dest, &fs::metadata(&dest).unwrap(), |_| {
            if !replaced {
                fs::rename(&dest, dir.path().join("previous"))?;
                fs::write(&dest, b"different")?;
                replaced = true;
            }
            Ok(())
        });
        assert_eq!(
            result.unwrap_err().to_string(),
            "a file changed during verification"
        );
        assert_eq!(fs::read(&dest).unwrap(), b"different");
    }

    #[cfg(unix)]
    #[test]
    fn verified_copy_compares_link_text_even_when_the_referent_is_missing() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let copy = dir.path().join("copy");
        let other = dir.path().join("other");
        std::os::unix::fs::symlink("missing", &source).unwrap();
        std::os::unix::fs::symlink("missing", &copy).unwrap();
        std::os::unix::fs::symlink("./missing", &other).unwrap();
        let check = CopyVerification::default();
        compare(&source, &copy, CopiedKind::Link, &check).unwrap();
        assert!(compare(&source, &other, CopiedKind::Link, &check).is_err());
    }

    #[test]
    fn verified_copy_can_stop_between_chunks_and_keeps_both_files() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("original.bin");
        let dest = dir.path().join("copy.bin");
        let contents = vec![3; 512 * 1024];
        fs::write(&source, &contents).unwrap();
        fs::copy(&source, &dest).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let _scope = CancelScope::enter(Some(&cancel));
        let result = compare_files(&source, &dest, &fs::metadata(&dest).unwrap(), |bytes| {
            assert!(bytes > 0 && bytes < contents.len());
            cancel.store(true, Ordering::Relaxed);
            check_cancel().map_err(io::Error::other)
        });
        assert_eq!(result.unwrap_err().to_string(), CANCELLED_MESSAGE);
        assert_eq!(fs::read(&source).unwrap(), contents);
        assert_eq!(fs::read(&dest).unwrap(), contents);
    }
}
