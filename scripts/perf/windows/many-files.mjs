#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Path checks of the frontend with many selected files, for two source trees in turns.
//   node many-files.mjs --before <tree> --after <tree> [--files 3000] [--runs 10] [--json <file>]
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { rolldown } from 'rolldown';

const { values: options } = parseArgs({
  options: {
    before: { type: 'string' },
    after: { type: 'string' },
    files: { type: 'string', default: '3000' },
    runs: { type: 'string', default: '10' },
    json: { type: 'string' },
  },
});
const output = fs.mkdtempSync(path.join(os.tmpdir(), 'vela-many-files-'));

async function load(side) {
  const source = path.resolve(options[side], 'src');
  const file = path.join(output, `${side}.mjs`);
  const bundle = await rolldown({
    input: 'many-files',
    platform: 'node',
    resolve: { alias: { '@': source } },
    plugins: [{
      name: 'entry',
      resolveId: id => id === 'many-files' ? path.join(source, 'many-files-entry.ts') : null,
      load: id => id.endsWith('many-files-entry.ts')
        ? 'export { removeNestedPaths } from "@/utils/file-operation-paths"; export { getBatchRenameProblemsByFolder } from "@/utils/item-names";'
        : null,
    }],
  });
  await bundle.write({ file, codeSplitting: false });
  return await import(pathToFileURL(file).href);
}

const files = Array.from({ length: Number(options.files) }, (_, index) => ({
  name: `photo ${index}.jpg`,
  path: `C:/data/pictures/holiday/photo ${index}.jpg`,
}));
// Some files are inside a selected folder, as in the results of a search.
const paths = [...files.map(file => file.path), 'C:/data/more', 'C:/data/more/inside.txt'];
const newNames = files.map((_, index) => `new ${index}.jpg`);
const cases = {
  'paste-check': ({ removeNestedPaths }) => removeNestedPaths(paths),
  'batch-rename-preview': ({ getBatchRenameProblemsByFolder }) => getBatchRenameProblemsByFolder(files, newNames, files, {
    foldCase: true,
    isValidName: () => true,
  }),
};

function summary(times) {
  const sorted = times.toSorted((first, second) => first - second);
  return {
    median: (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2,
    fastest: sorted[0],
    slowest: sorted.at(-1),
    times,
  };
}

try {
  const sides = {
    before: await load('before'),
    after: await load('after'),
  };
  const results = {};

  for (const [name, action] of Object.entries(cases)) {
    const times = {
      before: [],
      after: [],
    };
    const outputs = new Set();

    for (let index = 0; index < Number(options.runs); index++) {
      for (const side of index % 2 ? ['after', 'before'] : ['before', 'after']) {
        const start = performance.now();
        const result = action(sides[side]);
        times[side].push(performance.now() - start);
        outputs.add(JSON.stringify(result));
      }
    }

    const before = summary(times.before);
    const after = summary(times.after);
    results[name] = {
      before,
      after,
      sameOutput: outputs.size === 1,
    };
    const less = ((1 - (after.median / before.median)) * 100).toFixed(1);
    console.log(`${name}: before ${before.median.toFixed(1)} ms, after ${after.median.toFixed(1)} ms, ${less} % less, ${outputs.size === 1 ? 'same output' : 'OUTPUT DIFFERS'}`);
  }

  if (options.json) {
    fs.writeFileSync(options.json, JSON.stringify(results, null, 2));
  }
}
finally {
  fs.rmSync(output, {
    recursive: true,
    force: true,
  });
}
