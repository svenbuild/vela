#!/usr/bin/env node
// Drive a release build of Vela through WebDriver and time UI actions inside the webview.
// Started by `vela-perf.sh ui`, which provides the private display, D-Bus session and profile.
//   node ui-probe.mjs <binary> <home-dir> <profile-dir>
// Each result line is JSON. Latency is the time from the input event to the first frame
// after the last DOM change it caused; longest is the longest frame in that window.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [bin, home, profile] = process.argv.slice(2);
const port = Number(process.env.PERF_WD_PORT || 4744);
const base = `http://127.0.0.1:${port}`;
const nativeDriver = process.env.PERF_NATIVE_DRIVER || 'WebKitWebDriver';
const tauriDriver = process.env.PERF_TAURI_DRIVER || path.join(os.homedir(), '.cargo/bin/tauri-driver');
const only = process.env.PERF_ONLY ? process.env.PERF_ONLY.split(',') : null;
// PERF_QUICK=1 runs only startup, the 10k folder, the media folders and the resource probes.
const quick = process.env.PERF_QUICK === '1';

function report(name, data) {
  console.log(JSON.stringify({ name, ...data }));
}

async function wd(method, url, body) {
  const response = await fetch(base + url, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await response.json();
  if (!response.ok) {
    throw new Error(`${method} ${url}: ${JSON.stringify(json.value)}`);
  }
  return json.value;
}

let session;
const run = (script, args = []) => wd('POST', `/session/${session}/execute/sync`, { script, args });
const runAsync = (script, args = []) => wd('POST', `/session/${session}/execute/async`, { script, args });

async function waitFor(script, timeoutMs = 120000, args = []) {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    const value = await run(script, args).catch(() => null);
    if (value) {
      return value;
    }
    await new Promise(resolve => setTimeout(resolve, 20));
  }
  throw new Error(`Timed out: ${script}`);
}

const KEY = { home: '\uE011', end: '\uE010', ctrl: '\uE009', shift: '\uE008', alt: '\uE00A', escape: '\uE00C', up: '\uE013', left: '\uE012', right: '\uE014', down: '\uE015', tab: '\uE004', f2: '\uE032' };

async function keys(...chord) {
  const down = chord.map(value => ({ type: 'keyDown', value }));
  const up = [...chord].reverse().map(value => ({ type: 'keyUp', value }));
  await wd('POST', `/session/${session}/actions`, { actions: [{ type: 'key', id: 'kb', actions: [...down, ...up] }] });
  await wd('DELETE', `/session/${session}/actions`);
}

async function pointer(selector, clicks, button = 0) {
  const [x, y] = await run(`const box = document.querySelector(arguments[0]).getBoundingClientRect();
    return [Math.round(box.left + Math.min(40, box.width / 2)), Math.round(box.top + box.height / 2)];`, [selector]);
  const actions = [{ type: 'pointerMove', duration: 0, origin: 'viewport', x, y }];
  for (let i = 0; i < clicks; i++) {
    actions.push({ type: 'pointerDown', button }, { type: 'pointerUp', button });
  }
  await wd('POST', `/session/${session}/actions`, {
    actions: [{ type: 'pointer', id: 'mouse', parameters: { pointerType: 'mouse' }, actions }],
  });
  await wd('DELETE', `/session/${session}/actions`);
}

// In-page recorder: the first input event after arm() starts the clock, a MutationObserver
// marks DOM changes and a requestAnimationFrame loop records frame times. With a condition,
// latency ends at the first frame where it holds; without, at the frame after the last DOM change.
const ENTRY = '[data-e2e-root="file-browser-entries"] [data-entry-path]';
const arm = condition => `
if (!window.__vp) {
  const vp = window.__vp = { armed: false };
  const start = event => { if (vp.armed && vp.t0 === null) vp.t0 = event.timeStamp || performance.now(); };
  for (const type of ['keydown', 'mousedown']) window.addEventListener(type, start, true);
  // The scrollbar fades in and out over 200 ms after content changes; that is decoration, not content.
  const isScrollbar = node => node.nodeType !== 1 || node.classList.contains('vela-ui-scroll-area-scrollbar');
  const isDecoration = r => (r.target.nodeType === 1 ? r.target : r.target.parentElement)?.closest('.vela-ui-scroll-area-scrollbar')
    || (r.type === 'childList' && [...r.addedNodes, ...r.removedNodes].every(isScrollbar));
  new MutationObserver(records => {
    if (!vp.armed) return;
    records = records.filter(r => !isDecoration(r));
    if (!records.length) return;
    vp.lastMutation = performance.now();
    if (!vp.firstMutation && vp.t0 !== null) vp.firstMutation = vp.lastMutation;
    if (vp.debug && vp.t0 !== null) {
      for (const r of records.slice(0, 3)) {
        const el = r.target.nodeType === 1 ? r.target : r.target.parentElement;
        vp.log.push(Math.round(vp.lastMutation - vp.t0) + ' ' + r.type + ' ' + (r.attributeName || '') + ' ' + (el?.className?.baseVal ?? el?.className ?? '').toString().slice(0, 60));
      }
    }
  })
    .observe(document.documentElement, { subtree: true, childList: true, attributes: true, characterData: true });
  // Time every IPC call; a build with src/utils/perf-trace.ts adds its own sections to window.__vt.
  const originalFetch = window.fetch;
  window.fetch = function (input) {
    const url = String(input?.url ?? input);
    if (!url.startsWith('ipc:')) return originalFetch.apply(this, arguments);
    const command = decodeURIComponent(url.split('/').pop());
    const began = performance.now();
    const settle = () => {
      const store = (window.__vt ??= {});
      const item = (store['ipc ' + command] ??= { n: 0, ms: 0, max: 0 });
      const duration = performance.now() - began;
      item.n++; item.ms += duration; item.max = Math.max(item.max, duration);
    };
    const result = originalFetch.apply(this, arguments);
    result.then(settle, settle);
    return result;
  };
}
window.__vt = {};
const vp = window.__vp;
Object.assign(vp, { armed: true, t0: null, firstMutation: 0, firstPaint: 0, lastMutation: 0, lastPaint: 0, readyAt: 0, frames: [], log: [], debug: ${!!process.env.PERF_DEBUG} });
vp.check = ${condition ? `() => { ${condition} }` : 'null'};
// A frame loop from an earlier measurement may still be queued; only the newest one records.
const generation = vp.generation = (vp.generation ?? 0) + 1;
let previous = 0;
const tick = ts => {
  if (!vp.armed || vp.generation !== generation) return;
  if (vp.t0 !== null) {
    // The frame that spans the input event counts too: a handler that blocks shows up there.
    if (previous) vp.frames.push(ts - previous);
    if (vp.lastMutation >= vp.t0 && vp.lastMutation > vp.lastPaint) vp.lastPaint = ts;
    if (vp.firstMutation && !vp.firstPaint) vp.firstPaint = ts;
    if (vp.check && !vp.readyAt && vp.check()) vp.readyAt = ts;
  }
  previous = ts;
  requestAnimationFrame(tick);
};
requestAnimationFrame(tick);
`;

const SETTLE = `
const [quietMs, timeoutMs, done] = arguments;
const vp = window.__vp;
const began = performance.now();
const poll = () => {
  const now = performance.now();
  const ready = vp.t0 !== null && (vp.check ? vp.readyAt > 0 : vp.lastPaint > 0);
  const quiet = now - Math.max(vp.lastMutation, vp.lastPaint, vp.readyAt) >= quietMs;
  const timedOut = now - began > timeoutMs;
  if ((ready && quiet) || timedOut) {
    vp.armed = false;
    const end = vp.check ? vp.readyAt : vp.lastPaint;
    done({
      latency: vp.t0 === null || !end ? null : Math.round(end - vp.t0),
      first: vp.t0 === null || !vp.firstPaint ? null : Math.round(vp.firstPaint - vp.t0),
      longest: Math.round(Math.max(0, ...vp.frames)),
      over50: vp.frames.filter(f => f > 50).length,
      trace: Object.fromEntries(Object.entries(window.__vt || {}).map(([k, v]) => [k, \`\${v.n}x \${Math.round(v.ms)}ms max \${Math.round(v.max)}\`])),
      ...(vp.debug ? { log: vp.log.slice(-25) } : {}),
      ...(timedOut ? { timedOut, active: document.activeElement?.outerHTML.slice(0, 200), value: document.activeElement?.value, rows: [...document.querySelectorAll('${ENTRY}')].slice(0, 3).map(e => e.getAttribute('data-entry-path')) } : {}),
    });
    return;
  }
  setTimeout(poll, 16);
};
poll();
`;

const SCROLL = `
const [frames, step, done] = arguments;
const scroller = document.querySelector('${ENTRY}')?.closest('.file-browser__scroll-area-viewport');
if (!scroller) { done({ error: 'no scroller' }); return; }
scroller.scrollTop = 0;
window.__vt = {};
const deltas = [], scripts = [], handlers = [], flushes = [];
let previous = 0, count = 0, blank = 0, began = 0;
const onCapture = () => { began = performance.now(); };
const onBubble = () => {
  const end = performance.now();
  handlers.push(end - began);
  // Vue queues its update as a microtask during the handler; this one runs after it.
  queueMicrotask(() => flushes.push(performance.now() - end));
};
let added = 0, attributes = 0;
const observer = new MutationObserver(records => {
  for (const record of records) {
    if (record.type === 'attributes') attributes++;
    for (const node of record.addedNodes) if (node.nodeType === 1) added += 1 + node.querySelectorAll('*').length;
  }
});
observer.observe(scroller, { subtree: true, childList: true, attributes: true });
scroller.addEventListener('scroll', onCapture, true);
scroller.addEventListener('scroll', onBubble);
const tick = ts => {
  // Scroll handlers and the Vue update they queue run before requestAnimationFrame callbacks.
  if (previous) { deltas.push(ts - previous); scripts.push(performance.now() - ts); }
  previous = ts;
  const box = scroller.getBoundingClientRect();
  const probe = document.elementFromPoint(box.left + 60, box.top + box.height / 2);
  if (!probe || !probe.closest('[data-entry-path]')) blank++;
  if (count++ >= frames) {
    scroller.removeEventListener('scroll', onCapture, true);
    scroller.removeEventListener('scroll', onBubble);
    observer.disconnect();
    const pick = (values, q) => {
      const sorted = [...values].sort((a, b) => a - b);
      return Math.round(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * q))] * 10) / 10;
    };
    done({ p50: pick(deltas, 0.5), p95: pick(deltas, 0.95), max: Math.round(Math.max(...deltas)),
      over20: deltas.filter(d => d > 20).length, scriptP50: pick(scripts, 0.5), scriptP95: pick(scripts, 0.95),
      handlerP50: pick(handlers, 0.5), flushP50: pick(flushes, 0.5),
      addedPerFrame: Math.round(added / deltas.length), attributesPerFrame: Math.round(attributes / deltas.length),
      rows: scroller.querySelectorAll('[data-entry-path]').length, nodes: scroller.querySelectorAll('*').length,
      frames: deltas.length, blank,
      trace: Object.fromEntries(Object.entries(window.__vt || {}).map(([k, v]) => [k, \`\${v.n}x \${Math.round(v.ms)}ms max \${Math.round(v.max)}\`])) });
    return;
  }
  scroller.scrollTop += step;
  requestAnimationFrame(tick);
};
requestAnimationFrame(tick);
`;

// PERF_SHOT=<dir> saves window screenshots at a few steps, to check the look.
async function shot(name) {
  if (process.env.PERF_SHOT) {
    fs.writeFileSync(path.join(process.env.PERF_SHOT, `${name}.png`), Buffer.from(await wd('GET', `/session/${session}/screenshot`), 'base64'));
  }
}

async function measure(name, action, { quietMs = 300, timeoutMs = 30000, condition = '' } = {}) {
  await run(arm(condition));
  await action();
  const result = await runAsync(SETTLE, [quietMs, timeoutMs]);
  if (!only || only.some(prefix => name.startsWith(prefix))) {
    report(name, result);
  }
}

const listed = target => `
const crumbs = document.querySelector('[data-e2e-root="address-bar-breadcrumbs"]');
return crumbs && crumbs.getAttribute('data-e2e-current-path') === ${JSON.stringify(target)}
  && !document.querySelector('[data-e2e-root="file-browser-loading"]')
  && !!document.querySelector('${ENTRY}');`;

async function openFolder(name, target, quietMs) {
  const selector = `${ENTRY}[data-entry-path="${target}"]`;
  await waitFor(`return !!document.querySelector(${JSON.stringify(selector)})`);
  await measure(name, () => pointer(selector, 2), { condition: listed(target), quietMs });
}

// Photos scroll in large icons; Videos shows whether making the first video thumbnail
// blocks the page (longest frame while the thumbnails load).
async function mediaSuite(home) {
  for (const [name, folder] of [['Photos', 'photos'], ['Videos', 'videos']]) {
    const target = path.join(home, name);
    // Without PERF_MEDIA the folders are missing or empty; an empty one never lists an entry.
    if (!fs.existsSync(target) || fs.readdirSync(target).length === 0) continue;
    await keys(KEY.ctrl, KEY.shift, '2');
    await openFolder(`open ${folder}`, target, 6000);
    if (folder === 'photos') await scroll(`scroll ${folder}`);
    await measure(`up from ${folder}`, () => keys(KEY.alt, KEY.up), { condition: listed(home) });
  }
  await keys(KEY.ctrl, KEY.shift, '6');
}

async function scroll(name) {
  if (only && !only.some(prefix => name.startsWith(prefix))) return;
  report(`${name} still`, await runAsync(SCROLL, [120, 0]));
  report(name, await runAsync(SCROLL, [300, 90]));
}

const ROW_TEXT = `
const texts = [...document.querySelectorAll('${ENTRY}')].map(e => e.getAttribute('data-entry-path'));`;

// WebKitWebDriver types "_" as "-" under Xvfb unless Shift is pressed explicitly.
const typeChar = character => (character === '_' ? keys(KEY.shift, '-') : keys(character));

async function typeFilter(name, text) {
  for (let i = 0; i < text.length; i++) {
    const query = text.slice(0, i + 1);
    await measure(`${name} '${query}'`, () => typeChar(text[i]), {
      condition: `${ROW_TEXT} return texts.length > 0 && texts.every(t => t.split('/').pop().includes(${JSON.stringify(query)}));`,
    });
  }
}

// Everyday actions in a normal folder (Projects: 20 folders, 180 files).
async function everydaySuite(home) {
  const projects = path.join(home, 'Projects');
  const small = path.join(projects, 'folder_00');
  const entry = name => `${ENTRY}[data-entry-path="${path.join(projects, name)}"]`;
  const selected = name => `return !!document.querySelector(${JSON.stringify(entry(name) + '[data-selected]')});`;
  const shown = selector => `return !!document.querySelector(${JSON.stringify(selector)});`;
  const gone = selector => `return !document.querySelector(${JSON.stringify(selector)});`;

  await openFolder('open normal folder', projects);
  await measure('select click', () => pointer(entry('folder_03'), 1), { condition: selected('folder_03') });
  await measure('select arrow down', () => keys(KEY.down), { condition: selected('folder_04') });
  await measure('context menu open', () => pointer(entry('folder_04'), 1, 2), { condition: shown('[role="menu"]') });
  await measure('context menu close', () => keys(KEY.escape), { condition: gone('[role="menu"]') });
  await measure('rename start', () => keys(KEY.f2), { condition: shown('.file-browser-inline-rename__input') });
  await measure('rename cancel', () => keys(KEY.escape), { condition: gone('.file-browser-inline-rename__input') });
  // A fresh profile shows the details pane.
  await measure('details pane close', () => keys(KEY.alt, 'p'));
  await measure('details pane open', () => keys(KEY.alt, 'p'));
  await shot('details-pane');
  await measure('select last (End)', () => keys(KEY.end), { condition: selected('item_179.sh') });
  await measure('quick view open', () => keys(' '), {
    condition: `return (window.__vt?.['ipc plugin:window|show']?.n ?? 0) > 0;`,
  });
  await run(`return window.__TAURI_INTERNALS__.invoke('plugin:window|hide', { label: 'quick-view' }).then(() => true, () => false);`);
  await measure('select first (Home)', () => keys(KEY.home), { condition: selected('folder_00') });
  await openFolder('open small folder', small);
  await measure('back', () => keys(KEY.alt, KEY.left), { condition: listed(projects) });
  await measure('forward', () => keys(KEY.alt, KEY.right), { condition: listed(small) });
  await measure('up', () => keys(KEY.alt, KEY.up), { condition: listed(projects) });
  await measure('new tab (normal)', () => keys(KEY.ctrl, 't'), { condition: listed(home) });
  await measure('switch tab', () => keys(KEY.ctrl, KEY.tab), { condition: listed(projects) });
  await measure('switch tab back', () => keys(KEY.ctrl, KEY.tab), { condition: listed(home) });
  await measure('close tab (normal)', () => keys(KEY.ctrl, 'w'), { condition: listed(projects) });
  await measure('settings open', () => keys(KEY.alt, '4'), { condition: shown('.settings-page') });
  await measure('settings back', () => keys(KEY.alt, '2'), { condition: listed(projects) });
  await measure('up to home', () => keys(KEY.alt, KEY.up), { condition: listed(home) });
}

async function folderSuite(label, folder) {
  await openFolder(`open ${label}`, folder);
  await scroll(`scroll ${label}`);
  for (let mode = 1; mode <= 7; mode++) {
    await measure(`view ${label} mode ${mode}`, () => keys(KEY.ctrl, KEY.shift, String(mode)));
  }
  await measure(`view ${label} details`, () => keys(KEY.ctrl, KEY.shift, '6'));
  const header = '.file-browser-list-view__header-item--sortable';
  await waitFor(`return !!document.querySelector('${header}')`);
  await measure(`sort ${label} by name`, () => pointer(header, 1));
  await measure(`sort ${label} back`, () => pointer(header, 1));
  await measure(`filter ${label} open`, () => keys(KEY.ctrl, 'f'));
  await typeFilter(`filter ${label}`, 'file_00999');
  // Ends when the full list is back; the filter popover then still fades out.
  await measure(`filter ${label} clear`, () => keys(KEY.escape), {
    condition: `${ROW_TEXT} return texts.some(t => !t.split('/').pop().includes('file_00999'));`,
  });
  await keys(KEY.escape);
  await measure(`up from ${label}`, () => keys(KEY.alt, KEY.up), { condition: listed(home) });
}

// Where startup time goes: process start to page start (native side and webview), then the
// page's own timeline with every script, style and ipc:// request (Resource Timing records them).
async function startupTimeline() {
  const app = spawnSync('pgrep', ['-f', '-o', `^${bin}`], { encoding: 'utf8' }).stdout.trim();
  const ticks = Number(fs.readFileSync(`/proc/${app}/stat`, 'utf8').split(') ')[1].split(' ')[19]);
  const bootSeconds = Number(fs.readFileSync('/proc/stat', 'utf8').match(/^btime (\d+)/m)[1]);
  const processStart = (bootSeconds + ticks / 100) * 1000;
  const page = await run(`
const shown = document.querySelector('${ENTRY}');
const navigation = performance.getEntriesByType('navigation')[0];
return {
  origin: performance.timeOrigin,
  domContentLoaded: Math.round(navigation?.domContentLoadedEventEnd ?? 0),
  load: Math.round(navigation?.loadEventEnd ?? 0),
  paint: performance.getEntriesByType('paint').map(entry => entry.name + ' ' + Math.round(entry.startTime)),
  resources: performance.getEntriesByType('resource').filter(entry => entry.startTime < 5000)
    .map(entry => Math.round(entry.startTime) + '+' + Math.round(entry.duration) + ' ' + entry.name.replace(/^.*localhost\\//, '').slice(0, 70)),
  listedBy: shown ? Math.round(performance.now()) : null,
};`);
  return { processToPage: Math.round(page.origin - processStart), ...page, origin: undefined };
}

function waitForIndex() {
  const status = path.join(profile, 'data/io.github.svenbuild.Vela/global-search/status.json');
  const end = Date.now() + 120000;
  while (Date.now() < end) {
    try {
      const data = JSON.parse(fs.readFileSync(status, 'utf8'));
      if (data.last_scan_outcome === 'completed') return;
    }
    catch { /* not written yet */ }
    spawnSync('sleep', ['0.5']);
  }
  throw new Error('Index did not complete');
}

const driver = spawn(tauriDriver, ['--port', String(port), '--native-port', String(port + 1), '--native-driver', nativeDriver], {
  stdio: 'ignore',
});
try {
  await waitFor0();
  const before = Date.now();
  const created = await wd('POST', '/session', {
    capabilities: { alwaysMatch: { 'tauri:options': { application: bin, args: [home] } } },
  });
  session = created.sessionId;
  await wd('POST', `/session/${session}/timeouts`, { script: 300000 });
  await waitFor(listed(home));
  report('startup to listed home', { latency: Date.now() - before });
  report('startup timeline', await startupTimeline());
  await keys(KEY.escape);
  await keys(KEY.ctrl, KEY.shift, '6');
  await waitFor('return !!document.querySelector(".file-browser-list-view__entry")');

  if (!quick) await everydaySuite(home);
  await folderSuite('10k', path.join(home, 'fixture10k'));
  await mediaSuite(home);
  if (!quick) await fullSuite(home);
  await resources();
}
finally {
  if (session) {
    await wd('DELETE', `/session/${session}`).catch(() => {});
  }
  driver.kill();
}

async function fullSuite(home) {
  await folderSuite('100k', path.join(home, 'fixture'));

  await measure('new tab', () => keys(KEY.ctrl, 't'));
  await measure('close tab', () => keys(KEY.ctrl, 'w'));
  await measure('split right', () => keys(KEY.ctrl, KEY.shift, 's'));

  waitForIndex();
  await measure('global search open', () => keys(KEY.ctrl, KEY.shift, 'f'));
  const query = 'file_05555';
  for (let i = 0; i < query.length; i++) {
    await measure(`search '${query.slice(0, i + 1)}'`, () => typeChar(query[i]), { quietMs: 500 });
  }
  await keys(KEY.escape);

  // Backend round trips without rendering: median of 5 calls from the page.
  const IPC = `
const [command, args, done] = arguments;
const invoke = window.__TAURI_INTERNALS__.invoke;
(async () => {
  const times = [];
  let size = 0;
  for (let i = 0; i < 5; i++) {
    const began = performance.now();
    const result = await invoke(command, args);
    times.push(performance.now() - began);
    size = JSON.stringify(result).length;
  }
  times.sort((a, b) => a - b);
  done({ latency: Math.round(times[2]), kb: Math.round(size / 1024) });
})();`;
  const searchOptions = { limit: 500, include_files: true, include_directories: true, exact_match: false, typo_tolerance: true, min_score_threshold: null };
  for (const [name, command, args] of [
    ['ipc read_dir 10k', 'read_dir', { path: path.join(home, 'fixture10k') }],
    ['ipc read_dir 100k', 'read_dir', { path: path.join(home, 'fixture') }],
    ['ipc search \'file_0\'', 'global_search_query', { query: 'file_0', options: searchOptions }],
    ['ipc search \'file_05555\'', 'global_search_query', { query: 'file_05555', options: searchOptions }],
  ]) {
    if (!only || only.some(prefix => name.startsWith(prefix))) {
      report(name, await runAsync(IPC, [command, args]));
    }
  }
}

async function resources() {
  // Resources after use: lists were scrolled, panes split and searches run.
  if (!only || only.includes('idle')) {
    const app = spawnSync('pgrep', ['-f', '-o', `^${bin}`], { encoding: 'utf8' }).stdout.trim();
    const procstat = path.join(path.dirname(new URL(import.meta.url).pathname), 'procstat.py');
    // Wait until the app has used no CPU for 2 s (at most 60 s), so late work does not count as idle.
    spawnSync('python3', [procstat, 'quiet', app, '2000', '60']);
    for (const mode of [['mem', app], ['idle', app, '30']]) {
      const output = spawnSync('python3', [procstat, ...mode], { encoding: 'utf8' }).stdout;
      const lines = output.split('\n');
      report(`after use ${mode[0]}`, { total: lines.find(line => line.startsWith('TOTAL')) ?? output, detail: lines.slice(0, 16) });
    }
  }
}

async function waitFor0() {
  const end = Date.now() + 20000;
  while (Date.now() < end) {
    try {
      await fetch(`${base}/status`);
      return;
    }
    catch {
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  }
  throw new Error('tauri-driver did not start');
}
