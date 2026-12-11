// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// Sends the page's log to src-tauri/src/diagnostics.rs
// every 2 s. The regular send also tells Rust that the page is alive.
import { invoke as tauriInvoke } from '../../../node_modules/@tauri-apps/api/core.js';

type Level = 'info' | 'warn' | 'error';

interface PendingCall {
  cmd: string;
  args: unknown;
  started: number;
  reported: number;
}

interface CallStats {
  count: number;
  total: number;
  max: number;
  errors: number;
}

const SLOW_CALL_MS = 300;
const STILL_PENDING_MS = 3000;
const REPORT_PENDING_AT_MS = [3000, 10_000, 30_000, 120_000];
const FLUSH_EVERY_MS = 2000;
const STATS_EVERY_MS = 60_000;
const MAX_BUFFERED = 2000;

const buffer: Array<{
  level: Level;
  message: string;
}> = [];
const pending = new Map<number, PendingCall>();
const stats = new Map<string, CallStats>();
let nextCallId = 0;
let droppedEntries = 0;
let sending = false;
let inConsoleMirror = false;

function record(level: Level, message: string) {
  if (buffer.length >= MAX_BUFFERED) {
    droppedEntries++;
    return;
  }

  buffer.push({
    level,
    message,
  });
}

function describe(value: unknown, max = 400): string {
  let text: string;

  try {
    text = JSON.stringify(value, (key, item: unknown) => {
      if (SECRET_KEY.test(key)) return '<hidden>';
      if (item instanceof ArrayBuffer) return `<${item.byteLength} bytes>`;
      if (ArrayBuffer.isView(item)) return `<${item.byteLength} bytes>`;
      if (Array.isArray(item) && item.length > 20) return `<array of ${item.length}>`;
      return item;
    }) ?? String(value);
  }
  catch {
    text = String(value);
  }

  return text.length > max ? `${text.slice(0, max)}... (${text.length} chars)` : text;
}

const SECRET_KEY = /password|token|secret/i;

/** Only for calls that are logged, so normal calls cost nothing. */
function describeArgs(call: PendingCall | undefined): string {
  if (!call || /lan_share|archive/.test(call.cmd)) return '';
  return describe(call.args);
}

function describeError(error: unknown): string {
  if (error instanceof Error) return `${error.name}: ${error.message}\n${error.stack ?? ''}`;
  return describe(error, 1000);
}

export function trackInvoke<T>(cmd: string, args: unknown, call: () => Promise<T>): Promise<T> {
  const id = nextCallId++;
  const started = performance.now();
  pending.set(id, {
    cmd,
    // LAN share options carry a password.
    args,
    started,
    reported: 0,
  });

  function finish(error?: unknown) {
    const call = pending.get(id);
    pending.delete(id);
    const duration = performance.now() - started;
    const entry = stats.get(cmd) ?? {
      count: 0,
      total: 0,
      max: 0,
      errors: 0,
    };
    entry.count++;
    entry.total += duration;
    entry.max = Math.max(entry.max, duration);

    if (error !== undefined) {
      entry.errors++;
      record('warn', `invoke ${cmd} failed after ${Math.round(duration)} ms: ${describe(error, 600)} args ${describeArgs(call)}`);
    }
    else if (duration >= SLOW_CALL_MS) {
      record('warn', `slow invoke ${cmd} ${Math.round(duration)} ms args ${describeArgs(call)}`);
    }

    stats.set(cmd, entry);
  }

  let promise: Promise<T>;

  try {
    promise = call();
  }
  catch (error) {
    finish(error);
    throw error;
  }

  return promise.then(
    (value) => {
      finish();
      return value;
    },
    (error: unknown) => {
      finish(error ?? 'rejected');
      throw error;
    },
  );
}

function reportPendingCalls() {
  const now = performance.now();

  for (const call of pending.values()) {
    const age = now - call.started;

    while (call.reported < REPORT_PENDING_AT_MS.length && age >= REPORT_PENDING_AT_MS[call.reported]) {
      call.reported++;
      record('warn', `invoke ${call.cmd} still waiting after ${(age / 1000).toFixed(1)} s args ${describeArgs(call)}`);
    }
  }
}

function oldestPendingMs(): number {
  const now = performance.now();
  let oldest = 0;

  for (const call of pending.values()) {
    oldest = Math.max(oldest, now - call.started);
  }

  return Math.round(oldest);
}

function pendingSummary(olderThan: number): string[] {
  const now = performance.now();
  return [...pending.values()]
    .filter(call => now - call.started >= olderThan)
    .sort((a, b) => a.started - b.started)
    .slice(0, 30)
    .map(call => `${call.cmd} ${((now - call.started) / 1000).toFixed(1)} s ${describeArgs(call)}`);
}

function flush() {
  reportPendingCalls();

  // One send at a time: no pile-up while the main thread hangs.
  if (sending) return;

  if (droppedEntries > 0) {
    buffer.push({
      level: 'warn',
      message: `${droppedEntries} log entries dropped (buffer full)`,
    });
    droppedEntries = 0;
  }

  const entries = buffer.splice(0, buffer.length);
  sending = true;
  void tauriInvoke('diagnostics_log', {
    entries,
    visible: document.visibilityState === 'visible',
    pending: pendingSummary(STILL_PENDING_MS),
    oldestPendingMs: oldestPendingMs(),
  })
    .catch(() => {
      buffer.unshift(...entries.slice(-500));
    })
    .finally(() => {
      sending = false;
    });
}

function logStats() {
  const rows = [...stats.entries()]
    .sort((a, b) => b[1].total - a[1].total)
    .slice(0, 20)
    .map(([cmd, s]) => `${cmd} x${s.count} avg ${Math.round(s.total / s.count)} ms max ${Math.round(s.max)} ms${s.errors ? ` errors ${s.errors}` : ''}`);
  stats.clear();
  const memory = (performance as Performance & { memory?: { usedJSHeapSize: number } }).memory;
  const heap = memory ? `, JS heap ${Math.round(memory.usedJSHeapSize / 1024 / 1024)} MB` : '';
  record('info', `invokes last 60 s${heap}, ${document.querySelectorAll('*').length} DOM nodes: ${rows.join('; ') || 'none'}`);
}

function watchEventLoop() {
  let expected = performance.now() + 500;
  setInterval(() => {
    const now = performance.now();
    const lag = now - expected;
    expected = now + 500;

    if (lag >= 1000 && document.visibilityState === 'visible') {
      record('warn', `page event loop blocked ${Math.round(lag)} ms`);
    }
  }, 500);
}

function watchLongTasks() {
  try {
    new PerformanceObserver((list) => {
      for (const task of list.getEntries()) {
        if (task.duration >= 200) {
          record('warn', `long task ${Math.round(task.duration)} ms (${task.name})`);
        }
      }
    }).observe({
      type: 'longtask',
      buffered: true,
    });
  }
  catch {
    record('info', 'long task observer not available');
  }
}

function mirrorConsole() {
  for (const level of ['warn', 'error'] as const) {
    const original = console[level].bind(console);

    console[level] = (...items: unknown[]) => {
      if (!inConsoleMirror) {
        inConsoleMirror = true;

        try {
          record(level, `console.${level}: ${items.map(item => (item instanceof Error ? describeError(item) : describe(item, 1000))).join(' ')}`);
        }
        finally {
          inConsoleMirror = false;
        }
      }

      original(...items);
    };
  }
}

function install() {
  record('info', `page start: ${navigator.userAgent}, screen ${screen.width}x${screen.height} @${devicePixelRatio}, ${navigator.hardwareConcurrency} cpus, url ${location.href}`);
  window.addEventListener('error', (event) => {
    record('error', `uncaught error: ${event.message} at ${event.filename}:${event.lineno}:${event.colno}\n${event.error instanceof Error ? event.error.stack : ''}`);
  });
  window.addEventListener('unhandledrejection', (event) => {
    record('error', `unhandled rejection: ${describeError(event.reason)}`);
  });
  document.addEventListener('visibilitychange', () => {
    record('info', `visibility: ${document.visibilityState}`);
  });
  window.addEventListener('pagehide', flush);
  window.addEventListener('load', () => {
    record('info', `page loaded after ${Math.round(performance.now())} ms`);
  });
  mirrorConsole();
  watchLongTasks();
  watchEventLoop();
  setInterval(flush, FLUSH_EVERY_MS);
  setInterval(logStats, STATS_EVERY_MS);
}

install();
