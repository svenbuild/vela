#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Runs ui.mjs for two builds of the frontend in turns and prints the median, lowest and highest value.
//   node compare-ui.mjs --browser <chrome-headless-shell> --before-dist <dir> --before-list <json>
//                       --after-dist <dir> --after-list <json> [--runs 10] [--json <file>] [--max-minutes 60]
// A list is the read_dir answer of the same build: run its perf_bench with VELA_BENCH_RESPONSE=<json>.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';

const text = { type: 'string' };
const { values: options } = parseArgs({
  options: {
    'browser': text,
    'before-dist': text,
    'before-list': text,
    'after-dist': text,
    'after-list': text,
    'runs': {
      type: 'string',
      default: '10',
    },
    'json': text,
    // No new pair of runs starts after this time.
    'max-minutes': {
      type: 'string',
      default: '60',
    },
  },
});
const script = path.join(import.meta.dirname, 'ui.mjs');
const values = {};

function runOnce(side) {
  const output = execFileSync(process.execPath, [script, options[`${side}-dist`], options[`${side}-list`], options.browser], {
    encoding: 'utf8',
    windowsHide: true,
  });
  return output.split('\n').filter(entry => entry.startsWith('BENCH ')).map(line => JSON.parse(line.slice(6)));
}

const started = performance.now();

// One run each that does not count.
runOnce('before');
runOnce('after');

for (let index = 0; index < Number(options.runs) && performance.now() - started < options['max-minutes'] * 60_000; index++) {
  for (const side of index % 2 ? ['after', 'before'] : ['before', 'after']) {
    for (const { case: name, value } of runOnce(side)) {
      ((values[name] ??= {
        before: [],
        after: [],
      })[side]).push(value);
    }
  }
}

function summary(numbers) {
  const sorted = numbers.toSorted((first, second) => first - second);
  return {
    median: (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2,
    lowest: sorted[0],
    highest: sorted.at(-1),
    values: numbers,
  };
}

const results = {};

for (const [name, sides] of Object.entries(values)) {
  const before = summary(sides.before);
  const after = summary(sides.after);
  results[name] = {
    before,
    after,
  };
  const [first, second] = [before, after].map(({ median, lowest, highest }) =>
    `${median.toFixed(1)} (${lowest.toFixed(1)} to ${highest.toFixed(1)})`);
  console.log(`${name}: before ${first}, after ${second}, ${Math.round((1 - (after.median / before.median)) * 100)} % less`);
}

if (options.json) {
  fs.writeFileSync(options.json, JSON.stringify(results, null, 2));
}
