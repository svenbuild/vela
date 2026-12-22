#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// One run of the built frontend in a headless browser: start the app, open a large folder, select
// and copy all of it, and paste over 10,000 files that are already there.
//   node ui.mjs <dist> <read_dir answer of the same build> <headless browser>
// Prints one JSON line per value.
import fs from 'node:fs';
import { openBrowser, serve } from './headless-app.mjs';

const [dist, listingFile, executable] = process.argv.slice(2);
const listing = fs.readFileSync(listingFile);
const { path: folder } = JSON.parse(listing);
const START = folder.slice(0, folder.lastIndexOf('/'));

function entry(path, isDir) {
  const name = path.split('/').pop();
  return {
    name, ext: null, path, size: 0, item_count: null, modified_time: 1.7e12, accessed_time: 1.7e12, created_time: 1.7e12, mime: null, is_file: !isDir, is_dir: isDir, is_symlink: false, is_hidden: false, link_type: null, link_target: null, link_status: null, hard_link_count: null,
  };
}

function namesOf(answer) {
  const { entries } = JSON.parse(answer);
  return Array.isArray(entries) ? entries.map(({ name }) => name) : entries.names.split('/');
}

const missing = { path: '', status: 'missing', data: null, schemaVersion: null, error: null, recovery: null };

function readDir({ path }) {
  if (path === folder) {
    return listing;
  }

  const entries = [folder.split('/').pop(), 'target'].map(name => entry(`${path}/${name}`, true));

  for (let index = 0; index < 30; index++) {
    entries.push(entry(`${path}/note ${index}`, false));
  }

  return {
    path, entries, total_count: 32, dir_count: 2, file_count: 30, opened_directory_times: { modified_time: 0, accessed_time: 0, created_time: 0 },
  };
}

const conflicts = Array.from({ length: 10_000 }, (_, index) => ({
  source_path: `${START}/module ${index % 90}/file ${index}.ts`,
  source_name: `file ${index}.ts`,
  source_is_dir: false,
  source_size: index * 31,
  source_modified_ms: 1.7e12 + (index * 60_000),
  destination_path: `${START}/target/module ${index % 90}/file ${index}.ts`,
  destination_is_dir: false,
  destination_size: index * 30,
  destination_modified_ms: 1.7e12,
  relative_path: `module ${index % 90}/file ${index}.ts`,
  replace_removes_source: false,
}));
const dirs = Object.fromEntries(['appDataDir', 'appConfigDir', 'appLocalDataDir', 'appCacheDir', 'appLogDir'].map(name => [name, `C:/bench-app/${name}`]));
let nextResource = 1;
const EMPTY_CLIPBOARD = { paths: [], operation: 'copy', token: null };
let clipboard = EMPTY_CLIPBOARD;

const { server, origin, calls } = await serve(dist, {
  'get_launch_context': () => ({
    args: ['vela.exe', START], cwd: null, executableDir: null, hadAbsorbedShellPaths: false, hadDelegatedShellPaths: false,
  }),
  // Not the first start after an update, so no changelog opens.
  'get_startup_storage_bootstrap': () => ({
    userSettings: {
      ...missing, status: 'ready', data: { 'changelog.lastSeenVersion': '1.2.0', '__schemaVersion': 37 }, schemaVersion: 37,
    },
    workspaces: missing,
    userStats: missing,
  }),
  'get_platform_info': () => ({ os: 'windows', arch: 'x86_64' }),
  'read_system_clipboard_files': () => clipboard,
  'get_app_dirs': () => ({ ...dirs, isolatedRoot: 'C:/bench-app', portableRoot: null }),
  'get_dir_entry_with_timeout': ({ path }) => entry(path, true),
  'get_dir_entries_with_timeout': ({ paths }) => paths.map(path => entry(path, true)),
  'read_dir': readDir,
  'read_dir_with_timeout': readDir,
  'check_readable_dir': () => null,
  'path_exists': () => true,
  'paths_exist': ({ paths }) => paths.map(() => true),
  'paths_are_directories': ({ paths }) => paths.map(() => false),
  'check_conflicts': () => conflicts,
  'set_system_clipboard_files': ({ paths, operation }) => {
    clipboard = { paths, operation, token: `token ${nextResource++}` };
    return clipboard.token;
  },
  // As if three files of the folder were being written while it opened.
  'get_outdated_dir_entries': ({ path }) => [1, 2, 3].map(index => ({
    ...entry(`${path}/${namesOf(listing)[index * 1000]}`, false),
    size: 123_456,
  })),
  'get_dir_item_counts_batch': ({ paths }) => paths.map(path => ({ path, item_count: 1 })),
  'get_link_metadata_batch': () => [],
  'get_system_drives': () => [],
  'get_drive_lists': () => ({ mounted: [], unmounted: [] }),
  'get_mountable_devices': () => [],
  'get_dir_sizes_batch': () => [],
  'get_active_calculations': () => [],
  'recent_paths': () => [],
  'plugin:path|resolve_directory': () => 'C:/bench-app/dir',
  'plugin:path|join': ({ paths }) => paths.join('/'),
  'plugin:store|load': () => nextResource++,
  'plugin:store|get_store': () => null,
  'plugin:store|get': () => [null, false],
  'plugin:store|entries': () => [],
  'plugin:event|listen': () => nextResource++,
  'plugin:app|version': () => '1.2.0',
  'plugin:window|is_maximized': () => false,
  'plugin:window|is_fullscreen': () => false,
  'plugin:window|scale_factor': () => 1,
});
const browser = await openBrowser(executable);

function report(name, value) {
  console.log(`BENCH ${JSON.stringify({ case: name, value })}`);
}

/** With VELA_BENCH_DEBUG set to a folder: what the page looks like and which calls it made. */
async function debugScreenshot(page, name) {
  if (!process.env.VELA_BENCH_DEBUG) {
    return;
  }

  const { data } = await page.send('Page.captureScreenshot', { format: 'png' });
  fs.writeFileSync(`${process.env.VELA_BENCH_DEBUG}/${name}.png`, Buffer.from(data, 'base64'));
  console.log(page.messages.join('\n'), [...new Set(calls)].join(' '));
}

const row = path => `document.querySelector('[data-entry-path="${path}"]')`;

async function click(page, path, clickCount = 1) {
  const position = await page.run(`
    const box = ${row(path)}.getBoundingClientRect();
    return { x: box.x + 60, y: box.y + box.height / 2 };
  `);

  // All at once: under load, separate calls would be too slow for a double click.
  await Promise.all(Array.from({ length: clickCount * 2 }, (_, index) => page.send('Input.dispatchMouseEvent', {
    type: index % 2 ? 'mouseReleased' : 'mousePressed',
    ...position,
    button: 'left',
    clickCount: Math.floor(index / 2) + 1,
  })));
}

async function pressCtrl(page, key) {
  for (const type of ['rawKeyDown', 'keyUp']) {
    await page.send('Input.dispatchKeyEvent', {
      type, key, code: `Key${key.toUpperCase()}`, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0), modifiers: 2,
    });
  }
}

/** Work of the main thread since the page opened, in ms. */
async function mainThreadMs(page) {
  const { metrics } = await page.send('Performance.getMetrics');
  return metrics.find(({ name }) => name === 'TaskDuration').value * 1000;
}

/**
 * Runs `action` and reports the work it causes until the page is quiet: `work` is all of it on the
 * main thread, `blocked` only the tasks from 50 ms on, in which the page does not react.
 */
async function measureWork(page, name, action) {
  await page.run('window.longTasks.length = 0');
  const before = await mainThreadMs(page);
  await action();
  await page.run('await window.waitForQuiet(700)');
  report(`${name}-work-ms`, await mainThreadMs(page) - before);
  report(`${name}-blocked-ms`, await page.run('return window.longTasks.reduce((sum, [, duration]) => sum + duration, 0)'));
}

/** Also reports the ms from `event` (its `count`th time) until `condition` holds and is painted. */
async function measureUntilShown(page, name, { event, count = 1, condition }, action) {
  await page.run(`
    window.shownAfter = null;
    let seen = 0;
    window.addEventListener('${event}', function listener() {
      seen += 1;
      if (seen !== ${count}) return;
      window.removeEventListener('${event}', listener, true);
      const started = performance.now();
      requestAnimationFrame(function check() {
        if (!(${condition})) requestAnimationFrame(check);
        else setTimeout(() => { window.shownAfter = performance.now() - started; }, 0);
      });
    }, true);
  `);
  await measureWork(page, name, async () => {
    await action();
    report(`${name}-shown-ms`, await page.waitFor('window.shownAfter', 40_000).finally(() => debugScreenshot(page, name)));
  });
}

async function heapBytes(page) {
  await page.send('HeapProfiler.collectGarbage');
  return (await page.send('Runtime.getHeapUsage')).usedSize;
}

async function largeFolder() {
  const page = await browser.openPage(origin);
  await page.waitFor(row(folder));
  await page.run('await window.waitForQuiet(1000)');
  report('start-work-ms', await mainThreadMs(page));
  report('start-script-bytes', await page.run(`
    return performance.getEntriesByType('resource')
      .filter(entry => /\\.js$/.test(entry.name))
      .reduce((sum, entry) => sum + entry.decodedBodySize, 0);
  `));
  const heapBefore = await heapBytes(page);
  await measureUntilShown(page, 'open', {
    event: 'mouseup',
    count: 2,
    condition: `document.querySelector('[data-entry-path^="${folder}/"]')`,
  }, () => click(page, folder, 2));
  report('open-rows', await page.run('return Number(document.querySelector("[data-virtual-total-rows]").dataset.virtualTotalRows)'));

  await measureWork(page, 'select-all', () => pressCtrl(page, 'a'));
  await measureWork(page, 'copy-all', () => pressCtrl(page, 'c'));
  report('copied-paths', clipboard.paths.length);
  report('heap-after-open-select-copy-bytes', await heapBytes(page) - heapBefore);
  await page.close();
}

async function pasteConflicts() {
  clipboard = EMPTY_CLIPBOARD;
  const page = await browser.openPage(origin);
  await page.waitFor(row(`${START}/note 1`));
  await page.run('await window.waitForQuiet(1000)');
  const heapBefore = await heapBytes(page);
  await click(page, `${START}/note 1`);
  await pressCtrl(page, 'c');
  await click(page, `${START}/target`, 2);
  await page.waitFor(row(`${START}/target/note 1`));
  await measureUntilShown(page, 'conflicts', {
    event: 'keydown',
    condition: 'document.querySelector(".conflict-dialog__row")',
  }, () => pressCtrl(page, 'v'));
  report('conflicts-dom-rows', await page.run('return document.querySelectorAll(".conflict-dialog__row").length'));
  report('conflicts-heap-bytes', await heapBytes(page) - heapBefore);
  await page.close();
}

try {
  await largeFolder();
  await pasteConflicts();
}
finally {
  await browser.close();
  server.close();
}
