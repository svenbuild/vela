// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads and writes archive files in blocks. The archive crates read headers in pieces of a few
//! bytes and write a few KB at a time, and a network folder of the desktop (FUSE) sends one
//! request for each.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

/// The first block at a new place, for a jump that needs only a header.
const FIRST_BLOCK: usize = 16 * 1024;
/// The largest block while jumping from one small entry to the next.
const MAX_JUMP_BLOCK: usize = 128 * 1024;
/// The largest block while reading on without a gap.
const MAX_BLOCK: usize = 1024 * 1024;

/// Reads an archive whose reader jumps from entry to entry.
pub struct BlockReader {
    file: File,
    position: u64,
    /// What was read last, from `block_start` on.
    block: Vec<u8>,
    block_start: u64,
    block_size: usize,
}

impl BlockReader {
    pub fn new(file: File) -> Self {
        Self {
            file,
            position: 0,
            block: Vec::new(),
            block_start: 0,
            block_size: 0,
        }
    }

    /// Reads the block at `position`. It grows while the reads go on or skip little.
    fn next_block(&mut self) -> io::Result<()> {
        let block_end = self.block_start + self.block.len() as u64;
        let size = match self.position.checked_sub(block_end) {
            Some(0) => (self.block_size * 2).min(MAX_BLOCK),
            Some(gap) if gap <= self.block_size as u64 => (self.block_size * 2).min(MAX_JUMP_BLOCK),
            _ => 0,
        };
        self.block_size = size.max(FIRST_BLOCK);
        self.block.clear();
        self.block_start = self.position;
        self.file.seek(SeekFrom::Start(self.position))?;
        self.block.resize(self.block_size, 0);
        let result = self.file.read(&mut self.block);
        self.block.truncate(*result.as_ref().unwrap_or(&0));
        result.map(|_| ())
    }
}

impl Read for BlockReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let block_end = self.block_start + self.block.len() as u64;
        if !(self.block_start..block_end).contains(&self.position) {
            self.next_block()?;
        }
        let mut rest = &self.block[(self.position - self.block_start) as usize..];
        let count = rest.read(buffer)?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for BlockReader {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        self.position = match target {
            SeekFrom::Start(position) => position,
            SeekFrom::End(_) => self.file.seek(target)?,
            SeekFrom::Current(offset) => self
                .position
                .checked_add_signed(offset)
                .ok_or(io::ErrorKind::InvalidInput)?,
        };
        Ok(self.position)
    }
}

/// Writes a new file. Asking for the position does not end a block, unlike with `BufWriter`.
pub struct BlockWriter {
    writer: BufWriter<File>,
    position: u64,
}

impl BlockWriter {
    /// `file` must be empty.
    pub fn new(file: File) -> Self {
        Self {
            writer: BufWriter::with_capacity(MAX_BLOCK, file),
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

    #[test]
    fn reads_the_same_bytes_as_the_file_at_every_place() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("data");
        let data: Vec<u8> = (0..3_000_000u32).map(|n| (n * 31 / 7) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let mut file = File::open(&path).unwrap();
        let mut reader = BlockReader::new(File::open(&path).unwrap());

        let mut same = |target: SeekFrom, length: u64| {
            assert_eq!(reader.seek(target).unwrap(), file.seek(target).unwrap());
            let (mut read, mut expected) = (Vec::new(), Vec::new());
            (&mut reader).take(length).read_to_end(&mut read).unwrap();
            (&mut file).take(length).read_to_end(&mut expected).unwrap();
            assert!(read == expected, "{target:?} {length}");
        };
        same(SeekFrom::End(-22), 100);
        for entry in 0..200 {
            same(SeekFrom::Start(entry * 9_000), 30);
            same(SeekFrom::Current(12), 5_000);
        }
        same(SeekFrom::Current(-4_000), 10);
        same(SeekFrom::Start(100), 2_999_000);
        same(SeekFrom::Start(4_000_000), 10);
        same(SeekFrom::Start(0), u64::MAX);
        assert!(reader.seek(SeekFrom::Current(-4_000_000)).is_err());
    }

    #[test]
    fn small_entries_share_a_block_and_far_ones_read_little() {
        let temp = tempfile::tempdir().unwrap();
        let file = File::create_new(temp.path().join("data")).unwrap();
        file.set_len(400_000_000).unwrap();
        drop(file);
        let blocks_and_bytes = |step: u64| {
            let mut reader = BlockReader::new(File::open(temp.path().join("data")).unwrap());
            let (mut blocks, mut bytes, mut last) = (0, 0, u64::MAX);
            for entry in 0..100 {
                reader.seek(SeekFrom::Start(entry * step)).unwrap();
                reader.read_exact(&mut [0; 30]).unwrap();
                if reader.block_start != last {
                    last = reader.block_start;
                    blocks += 1;
                    bytes += reader.block.len();
                }
            }
            (blocks, bytes)
        };

        assert!(blocks_and_bytes(10_000).0 < 12);
        assert_eq!(blocks_and_bytes(4_000_000), (100, 100 * FIRST_BLOCK));
    }
}
