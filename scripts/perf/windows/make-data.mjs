#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Writes the folders that the benchmarks read. The seed is fixed, so every run has the same data.
//   node scripts/perf/windows/make-data.mjs <empty folder>
import fs from 'node:fs';
import path from 'node:path';

const root = process.argv[2];

if (!root) {
  console.error('Usage: make-data.mjs <folder>');
  process.exit(1);
}

let state = 0;

function random() {
  state = (state + 0x6D2B79F5) | 0;
  let value = Math.imul(state ^ (state >>> 15), 1 | state);
  value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
  return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
}

const pick = values => values[Math.floor(random() * values.length)];
const WORDS = ['report', 'invoice', 'holiday', 'meeting', 'draft', 'budget', 'export', 'backup', 'photo', 'sensor', 'config', 'module', 'index', 'readme', 'Prüfung', 'Übersicht'];
const EXTENSIONS = ['jpg', 'png', 'pdf', 'docx', 'xlsx', 'txt', 'md', 'ts', 'vue', 'rs', 'c', 'h', 'json', 'log', 'zip', 'mp4'];

function fileName(index) {
  return `${pick(WORDS)}-${pick(WORDS)}_${index}.${pick(EXTENSIONS)}`;
}

function writeFiles(folder, count, maxBytes) {
  fs.mkdirSync(folder, { recursive: true });

  for (let index = 0; index < count; index++) {
    const file = path.join(folder, fileName(index));
    fs.writeFileSync(file, 'x'.repeat(Math.floor(random() * maxBytes)));
    const modified = 1_600_000_000 + Math.floor(random() * 150_000_000);
    fs.utimesSync(file, modified, modified);
  }
}

const MAX_DEPTH = 8;

function writeTree(folder, folderCount, filesPerFolder, maxBytes) {
  const folders = [{
    folder,
    depth: 0,
  }];

  while (folders.length < folderCount) {
    const parent = pick(folders);

    if (parent.depth < MAX_DEPTH) {
      folders.push({
        folder: path.join(parent.folder, `${pick(WORDS)}${folders.length}`),
        depth: parent.depth + 1,
      });
    }
  }

  for (const child of folders) {
    writeFiles(child.folder, Math.floor(random() * filesPerFolder * 2), maxBytes);
  }
}

function section(name, write) {
  const folder = path.join(root, name);

  if (fs.existsSync(folder)) {
    return;
  }

  // Every folder has its own seed, so it stays the same when others are added.
  state = [...name].reduce((sum, letter) => (sum * 31) + letter.charCodeAt(0), 20261222) | 0;
  const building = `${folder}.building`;
  fs.rmSync(building, { recursive: true, force: true });
  write(building);
  fs.renameSync(building, folder);
  console.log(`${name} ready`);
}

section('flat-100', folder => writeFiles(folder, 100, 20_000));
section('flat-900', folder => writeFiles(folder, 900, 200));
section('flat-1k', folder => writeFiles(folder, 1000, 200));
section('flat-10k', folder => writeFiles(folder, 10_000, 200));
section('flat-100k', folder => writeFiles(folder, 100_000, 200));
section('subfolders', (folder) => {
  for (let index = 0; index < 50; index++) {
    writeFiles(path.join(folder, `${pick(WORDS)}-${index}`), 1000, 200);
  }
});
section('tree', folder => writeTree(folder, 3000, 20, 200));
section('project', folder => writeTree(folder, 500, 20, 200));
section('merge-target', folder => fs.cpSync(path.join(root, 'project'), path.join(folder, 'project'), {
  recursive: true,
  preserveTimestamps: true,
}));
section('documents', (folder) => {
  fs.mkdirSync(folder, { recursive: true });

  for (let index = 0; index < 600; index++) {
    const lines = [];
    let length = Math.floor(random() * 600_000);

    while (length > 0) {
      const line = `${Math.floor(random() * 1e6)};${pick(WORDS)};${pick(WORDS)} ${pick(WORDS)};${random().toFixed(4)}`;
      lines.push(line);
      length -= line.length + 1;
    }

    fs.writeFileSync(path.join(folder, `${pick(WORDS)}_${index}.csv`), lines.join('\n'));
  }
});
section('small-files', folder => writeTree(folder, 200, 15, 16_384));
