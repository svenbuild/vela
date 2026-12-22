// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! Listings as columns. One JSON object per entry repeats every key, the folder and the MIME
//! type, which is most of the data of a large folder. `src/utils/dir-entry-table.ts` turns the
//! table back into the same entries.

use super::types::{DirEntry, DirEntryLinkStatus, DirEntryLinkType};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};

/// Short lists stay plain objects.
const MIN_TABLE_ENTRIES: usize = 64;

const IS_FILE: u8 = 1;
const IS_DIR: u8 = 2;
const IS_SYMLINK: u8 = 4;
const IS_HIDDEN: u8 = 8;

/// The columns have one value per entry, in the order of the entries.
#[derive(Serialize)]
struct EntryTable<'a> {
    /// The names, separated by `/`, which no name can contain.
    names: String,
    /// The distinct folders with their last `/`; `folder` holds the index for each entry.
    folders: Vec<&'a str>,
    folder: Vec<usize>,
    /// The distinct pairs of extension and MIME type; `kind` holds the index for each entry.
    kinds: Vec<(Option<&'a str>, Option<&'a str>)>,
    kind: Vec<usize>,
    size: Vec<u64>,
    modified_time: Vec<u64>,
    accessed_time: Vec<u64>,
    created_time: Vec<u64>,
    flags: Vec<u8>,
    /// What only some entries have, by the index of the entry.
    details: BTreeMap<usize, EntryDetails<'a>>,
}

#[derive(Serialize)]
struct EntryDetails<'a> {
    item_count: Option<u32>,
    link_type: Option<DirEntryLinkType>,
    link_target: Option<&'a str>,
    link_status: Option<DirEntryLinkStatus>,
    hard_link_count: Option<u64>,
}

/// The index of `value` in `values`, which gets it when it is new.
fn index_of<T: Copy + Eq + std::hash::Hash>(
    values: &mut Vec<T>,
    indexes: &mut HashMap<T, usize>,
    value: T,
) -> usize {
    // Most entries are in the same folder as the one before.
    if values.last() == Some(&value) {
        return values.len() - 1;
    }
    *indexes.entry(value).or_insert_with(|| {
        values.push(value);
        values.len() - 1
    })
}

impl<'a> EntryTable<'a> {
    /// `None` when an entry's path is not its folder plus its name.
    fn new(entries: &'a [DirEntry]) -> Option<Self> {
        let count = entries.len();
        let mut names =
            String::with_capacity(entries.iter().map(|entry| entry.name.len() + 1).sum());
        let (mut folders, mut folder_indexes) = (Vec::new(), HashMap::new());
        let (mut kinds, mut kind_indexes) = (Vec::new(), HashMap::new());
        let mut folder = Vec::with_capacity(count);
        let mut kind = Vec::with_capacity(count);

        for (index, entry) in entries.iter().enumerate() {
            let parent = entry.path.strip_suffix(entry.name.as_str())?;
            if !parent.ends_with('/') || entry.name.contains('/') {
                return None;
            }
            if index > 0 {
                names.push('/');
            }
            names.push_str(&entry.name);
            folder.push(index_of(&mut folders, &mut folder_indexes, parent));
            kind.push(index_of(
                &mut kinds,
                &mut kind_indexes,
                (entry.ext.as_deref(), entry.mime.as_deref()),
            ));
        }

        Some(Self {
            names,
            folders,
            folder,
            kinds,
            kind,
            size: entries.iter().map(|entry| entry.size).collect(),
            modified_time: entries.iter().map(|entry| entry.modified_time).collect(),
            accessed_time: entries.iter().map(|entry| entry.accessed_time).collect(),
            created_time: entries.iter().map(|entry| entry.created_time).collect(),
            flags: entries.iter().map(flags).collect(),
            details: entries.iter().enumerate().filter_map(details).collect(),
        })
    }
}

fn flags(entry: &DirEntry) -> u8 {
    [
        (entry.is_file, IS_FILE),
        (entry.is_dir, IS_DIR),
        (entry.is_symlink, IS_SYMLINK),
        (entry.is_hidden, IS_HIDDEN),
    ]
    .into_iter()
    .filter(|(is_set, _)| *is_set)
    .map(|(_, flag)| flag)
    .sum()
}

fn details((index, entry): (usize, &DirEntry)) -> Option<(usize, EntryDetails<'_>)> {
    let has_details = entry.item_count.is_some()
        || entry.link_type.is_some()
        || entry.link_target.is_some()
        || entry.link_status.is_some()
        || entry.hard_link_count.is_some();
    has_details.then(|| {
        (
            index,
            EntryDetails {
                item_count: entry.item_count,
                link_type: entry.link_type,
                link_target: entry.link_target.as_deref(),
                link_status: entry.link_status,
                hard_link_count: entry.hard_link_count,
            },
        )
    })
}

/// For `#[serde(serialize_with)]` on a list of entries that goes to the frontend.
pub(crate) fn serialize_entries<S: Serializer>(
    entries: &Vec<DirEntry>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if entries.len() >= MIN_TABLE_ENTRIES {
        if let Some(table) = EntryTable::new(entries) {
            return table.serialize(serializer);
        }
    }
    entries.serialize(serializer)
}

#[cfg(test)]
mod tests {
    use super::super::types::DirEntry;
    use super::*;

    #[derive(Serialize)]
    struct Listing(#[serde(serialize_with = "serialize_entries")] Vec<DirEntry>);

    fn entries(count: usize) -> Vec<DirEntry> {
        (0..count)
            .map(|index| {
                let folder = if index % 3 == 0 { "C:/a/b" } else { "C:/a" };
                super::super::listed_entry(
                    format!("{folder}/file {index}.txt"),
                    index % 5 == 0,
                    index as u64,
                    1_600_000_000_000 + index as u64,
                    (index % 5 == 0).then_some(7),
                )
            })
            .collect()
    }

    #[test]
    fn a_long_list_becomes_a_table_with_every_value() {
        let entries = entries(100);
        let table = serde_json::to_value(Listing(entries)).unwrap();

        assert_eq!(
            table["names"].as_str().unwrap().split('/').nth(41),
            Some("file 41.txt")
        );
        assert_eq!(table["folders"], serde_json::json!(["C:/a/b/", "C:/a/"]));
        assert_eq!(table["folder"][41], 1);
        assert_eq!(
            table["kinds"],
            serde_json::json!([["txt", null], ["txt", "text/plain"]])
        );
        assert_eq!(table["size"][41], 41);
        assert_eq!(table["modified_time"][41], 1_600_000_000_041u64);
        assert_eq!(table["flags"][40], IS_DIR);
        assert_eq!(table["flags"][41], IS_FILE);
        assert_eq!(table["details"]["40"]["item_count"], 7);
        assert!(table["details"].get("41").is_none());
    }

    #[test]
    fn short_lists_and_unusual_paths_stay_plain() {
        let is_plain = |entries| serde_json::to_value(Listing(entries)).unwrap().is_array();

        assert!(is_plain(entries(MIN_TABLE_ENTRIES - 1)));
        assert!(!is_plain(entries(MIN_TABLE_ENTRIES)));

        let mut unusual = entries(100);
        unusual[50].name = "shown under another name".to_string();
        assert!(is_plain(unusual));
    }
}
