// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Runs the built frontend in a headless browser, without the app and without a window. A small
// server answers the backend calls with prepared files, over HTTP like the real IPC on Windows.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';

const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.png': 'image/png', '.jpg': 'image/jpeg', '.webp': 'image/webp',
};

/** `answers` maps a command to a function of its arguments; a string or Buffer is sent as it is. */
export function serve(dist, answers) {
  const calls = [];
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, 'http://localhost');

    if (request.method === 'POST' && url.pathname.startsWith('/ipc/')) {
      const chunks = [];
      request.on('data', chunk => chunks.push(chunk));
      request.on('end', () => {
        const command = decodeURIComponent(url.pathname.slice(5));
        const args = JSON.parse(Buffer.concat(chunks).toString() || '{}');
        let answer = answers[command]?.(args) ?? null;
        calls.push(command);

        if (answer instanceof Error) {
          response.writeHead(500, { 'content-type': 'application/json' });
          response.end(JSON.stringify(answer.message));
          return;
        }

        answer = Buffer.isBuffer(answer) ? answer : Buffer.from(JSON.stringify(answer));
        response.writeHead(200, {
          'content-type': 'application/json',
          'content-length': answer.length,
        });
        response.end(answer);
      });
      return;
    }

    let file = path.join(dist, path.normalize(decodeURIComponent(url.pathname)));

    if (!file.startsWith(path.resolve(dist)) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
      file = path.join(dist, 'index.html');
    }

    response.writeHead(200, { 'content-type': MIME[path.extname(file)] ?? 'application/octet-stream' });
    response.end(fs.readFileSync(file));
  });

  return new Promise(resolve => server.listen(0, '127.0.0.1', () => resolve({
    server,
    calls,
    origin: `http://127.0.0.1:${server.address().port}`,
  })));
}

/** Replaces the bridge to the app, before any script of the page runs. */
function installBridge() {
  const callbacks = new Map();
  let nextId = 1;
  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: {
        windowLabel: 'main',
        label: 'main',
      },
    },
    plugins: {
      path: {
        sep: '\\',
        delimiter: ';',
      },
    },
    convertFileSrc: (file, protocol = 'asset') => `http://${protocol}.localhost/${encodeURIComponent(file)}`,
    transformCallback(callback, once) {
      const id = nextId++;
      callbacks.set(id, (data) => {
        if (once) callbacks.delete(id);
        callback?.(data);
      });
      return id;
    },
    unregisterCallback: id => callbacks.delete(id),
    runCallback: (id, data) => callbacks.get(id)?.(data),
    async invoke(command, args) {
      const response = await fetch(`/ipc/${encodeURIComponent(command)}`, {
        method: 'POST',
        body: JSON.stringify(args ?? {}),
      });
      const answer = await response.json();
      if (!response.ok) throw answer;
      return answer;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_OS_PLUGIN_INTERNALS__ = {
    platform: 'windows', family: 'windows', os_type: 'windows', arch: 'x86_64', eol: '\r\n', version: '10.0.26100', exe_extension: 'exe',
  };
  window.isTauri = true;
  window.longTasks = [];
  const observer = new PerformanceObserver(list => addTasks(list.getEntries()));

  function addTasks(entries) {
    for (const task of entries) window.longTasks.push([task.startTime, task.duration]);
  }

  observer.observe({
    type: 'longtask',
    buffered: true,
  });
  // Resolves once no long task ended for `quietMs`, so none is missed or counted later.
  window.waitForQuiet = async (quietMs) => {
    const called = performance.now();

    for (;;) {
      await new Promise(resolve => setTimeout(resolve, 100));
      addTasks(observer.takeRecords());
      const lastEnd = Math.max(called, ...window.longTasks.map(([start, duration]) => start + duration));
      if (performance.now() - lastEnd > quietMs) return;
    }
  };
}

export async function openBrowser(executable) {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'vela-headless-'));
  const browser = spawn(executable, [
    '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--disable-gpu', '--window-size=1600,1000', 'about:blank',
  ], {
    windowsHide: true,
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  const endpoint = await new Promise((resolve, reject) => {
    let output = '';
    browser.stderr.on('data', (chunk) => {
      output += chunk;
      const match = output.match(/ws:\/\/\S+/);
      if (match) resolve(match[0]);
    });
    browser.on('exit', () => reject(new Error(`The browser ended: ${output}`)));
  });
  const socket = new WebSocket(endpoint);
  await new Promise(resolve => socket.addEventListener('open', resolve, { once: true }));
  const pending = new Map();
  const listeners = [];
  let nextId = 1;
  socket.addEventListener('message', (event) => {
    const message = JSON.parse(event.data);

    if (message.id) {
      const { resolve, reject } = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) reject(new Error(message.error.message));
      else resolve(message.result);
    }
    else {
      listeners.forEach(listener => listener(message));
    }
  });

  function send(method, params = {}, sessionId = undefined) {
    const id = nextId++;
    socket.send(JSON.stringify({
      id,
      method,
      params,
      sessionId,
    }));
    return new Promise((resolve, reject) => pending.set(id, {
      resolve,
      reject,
    }));
  }

  async function openPage(url) {
    const { browserContextId } = await send('Target.createBrowserContext');
    const { targetId } = await send('Target.createTarget', {
      url: 'about:blank',
      browserContextId,
      width: 1600,
      height: 1000,
    });
    const { sessionId } = await send('Target.attachToTarget', {
      targetId,
      flatten: true,
    });
    const page = (method, params) => send(method, params, sessionId);
    const messages = [];
    listeners.push((message) => {
      if (message.sessionId !== sessionId) return;

      if (message.method === 'Runtime.consoleAPICalled') {
        messages.push(message.params.args.map(arg => arg.value ?? arg.description).join(' '));
      }
      else if (message.method === 'Runtime.exceptionThrown') {
        messages.push(`EXCEPTION ${message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text}`);
      }
    });
    await page('Runtime.enable');
    await page('Page.enable');
    await page('Performance.enable');
    await page('Page.addScriptToEvaluateOnNewDocument', { source: `(${installBridge})()` });
    await page('Page.navigate', { url });

    async function run(script) {
      const { result, exceptionDetails } = await page('Runtime.evaluate', {
        expression: `(async () => { ${script} })()`,
        awaitPromise: true,
        returnByValue: true,
      });
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    }

    async function waitFor(script, timeoutMs = 10_000) {
      const end = Date.now() + timeoutMs;

      while (Date.now() < end) {
        const value = await run(`return ${script}`).catch(() => null);
        if (value) return value;
        await new Promise(resolve => setTimeout(resolve, 20));
      }

      throw new Error(`Timed out: ${script}\n${messages.slice(-10).join('\n')}`);
    }

    return {
      send: page,
      run,
      waitFor,
      messages,
      close: () => send('Target.disposeBrowserContext', { browserContextId }),
    };
  }

  async function close() {
    const ended = new Promise(resolve => browser.once('exit', resolve));
    await send('Browser.close').catch(() => {});
    await ended;
    fs.rmSync(profile, {
      recursive: true,
      force: true,
      maxRetries: 10,
      retryDelay: 200,
    });
  }

  return {
    openPage,
    close,
  };
}
