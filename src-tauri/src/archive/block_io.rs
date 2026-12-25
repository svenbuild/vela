// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes archive files in blocks. The archive crates write a few KB at a time, and a network
//! folder of the desktop (FUSE) sends one request for each write.

use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};

const BLOCK: usize = 1024 * 1024;

/// Writes a new file. Asking for the position does not end a block, unlike with `BufWriter`.
pub struct BlockWriter {
    writer: BufWriter<File>,
    position: u64,
}

impl BlockWriter {
    /// `file` must be empty.
    pub fn new(file: File) -> Self {
        Self {
            writer: BufWriter::with_capacity(BLOCK, file),
            position: 0,
        }
    }

    /// Writes the last block and returns the file.
    pub fn into_file(self) -> io::Result<File> {
        Ok(self.writer.into_inner()?)
    }
}

impl Write for BlockWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let count = self.writer.write(buffer)?;
        self.position += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

impl Seek for BlockWriter {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let stays = match target {
            SeekFrom::Start(position) => position == self.position,
            SeekFrom::Current(offset) => offset == 0,
            SeekFrom::End(_) => false,
        };
        if !stays {
            self.position = self.writer.seek(target)?;
        }
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_same_bytes_as_a_file_with_jumps_in_between() {
        let temp = tempfile::tempdir().unwrap();
        let paths = [temp.path().join("plain"), temp.path().join("blocks")];
        let mut plain = File::create_new(&paths[0]).unwrap();
        let mut blocks = BlockWriter::new(File::create_new(&paths[1]).unwrap());
        let mut both = |target: SeekFrom, bytes: &[u8]| {
            assert_eq!(plain.seek(target).unwrap(), blocks.seek(target).unwrap());
            plain.write_all(bytes).unwrap();
            blocks.write_all(bytes).unwrap();
            assert_eq!(
                plain.stream_position().unwrap(),
                blocks.stream_position().unwrap()
            );
        };

        for entry in 0..200u8 {
            both(SeekFrom::Current(0), &[entry; 9_000]);
        }
        both(SeekFrom::Start(14), b"size");
        both(SeekFrom::End(0), &[7; 1_500_000]);
        both(SeekFrom::Current(-10), b"header");
        both(SeekFrom::End(5), b"end");

        blocks.into_file().unwrap();
        assert!(std::fs::read(&paths[0]).unwrap() == std::fs::read(&paths[1]).unwrap());
    }
}
