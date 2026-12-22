#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Runs the benchmarks of two builds in turns and prints the median, fastest and slowest run.
//   node compare.mjs --data <folder of make-data.mjs> --before <test binary> --after <test binary>
//                    [--cases list-10k,zip] [--runs 10] [--json <file>]
// Build the test binary with: cargo test --release --lib --no-run
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import { parseArgs } from 'node:util';

const { values: options } = parseArgs({
  options: {
    data: { type: 'string' },
    before: { type: 'string' },
    after: { type: 'string' },
    cases: {
      type: 'string',
      default: 'list-100,list-900,list-1k,list-10k,list-100k,item-counts,copy-scan,conflicts,copy-small-files,compare-content,search-name,search-all,folder-icons,zip',
    },
    runs: {
      type: 'string',
      default: '10',
    },
    json: { type: 'string' },
  },
});

/** A run that ends without a result is reported and repeated, at most twice. */
function runOnce(binary, name, repeats = 2) {
  const { status, stdout, stderr } = spawnSync(binary, ['perf_bench::run', '--exact', '--ignored', '--nocapture'], {
    env: {
      ...process.env,
      VELA_BENCH_CASE: name,
      VELA_BENCH_DATA: options.data,
      VELA_BENCH_RESPONSE: undefined,
    },
    encoding: 'utf8',
    windowsHide: true,
  });
  const line = stdout.split('\n').find(text => text.includes('BENCH '));

  if (status !== 0 || !line) {
    if (repeats > 0) {
      console.log(`${name}: ${binary} ended with ${status}, repeated`);
      return runOnce(binary, name, repeats - 1);
    }

    throw new Error(`${name} failed\n${stdout}\n${stderr}`);
  }

  return JSON.parse(line.slice(line.indexOf('{')));
}

function summary(runs) {
  const times = runs.map(run => run.ms).sort((first, second) => first - second);
  return {
    median: (times[(times.length - 1) >> 1] + times[times.length >> 1]) / 2,
    fastest: times[0],
    slowest: times.at(-1),
    count: runs[0].count,
    digests: [...new Set(runs.map(run => run.digest))],
    times,
  };
}

const results = {};

for (const name of options.cases.split(',')) {
  const sides = Object.entries({
    before: options.before,
    after: options.after,
  }).filter(([, binary]) => binary);
  // One run each that does not count, so both find the folders in the file cache.
  sides.forEach(([, binary]) => runOnce(binary, name));
  const runs = {
    before: [],
    after: [],
  };

  for (let index = 0; index < Number(options.runs); index++) {
    for (const [side, binary] of index % 2 ? sides.toReversed() : sides) {
      runs[side].push(runOnce(binary, name));
    }
  }

  const result = Object.fromEntries(sides.map(([side]) => [side, summary(runs[side])]));
  results[name] = result;
  const text = sides.map(([side]) => {
    const { median, fastest, slowest, count } = result[side];
    return `${side} ${median.toFixed(1)} ms (${fastest.toFixed(1)} to ${slowest.toFixed(1)}, count ${count})`;
  });

  if (result.before && result.after) {
    const digests = new Set([...result.before.digests, ...result.after.digests]);
    result.sameOutput = digests.size === 1;
    text.push(`${Math.round((1 - (result.after.median / result.before.median)) * 100)} % less`);
    text.push(result.sameOutput ? 'same output' : `OUTPUT DIFFERS ${[...digests].join(' ')}`);
  }

  console.log(`${name}: ${text.join(', ')}`);

  if (options.json) {
    fs.writeFileSync(options.json, JSON.stringify(results, null, 2));
  }
}
