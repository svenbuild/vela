// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export type NetworkProtocol = 'smb' | 'sftp' | 'nfs';

export type NetworkLocation = {
  protocol: NetworkProtocol;
  host: string;
  port: number | null;
  username: string | null;
  remote_path: string;
  map_drive: boolean;
};

export type NfsLocation = {
  source: string;
  mount_point: string;
  can_mount: boolean;
  mounted: boolean;
};

function isCanonicalHost(host: string): boolean {
  if (/^[a-z0-9_][a-z0-9_.-]*$/i.test(host)) {
    return true;
  }

  if (!/^[a-f0-9:.]+$/i.test(host) || !host.includes(':')) {
    return false;
  }

  try {
    return Boolean(new URL(`http://[${host}]/`).hostname);
  }
  catch {
    return false;
  }
}

export function parseNetworkLocation(value: unknown): NetworkLocation | null {
  if (!value || typeof value !== 'object') {
    return null;
  }

  const { protocol, host, remote_path, username, port, map_drive } = value as Partial<NetworkLocation>;

  if ((protocol !== 'smb' && protocol !== 'sftp' && protocol !== 'nfs')
    || typeof host !== 'string' || !isCanonicalHost(host)
    || typeof remote_path !== 'string' || /[\\\p{Cc}\p{Cs}]/u.test(remote_path)
    || remote_path.split('/').some(segment => segment === '.' || segment === '..')
    || (protocol === 'smb' ? !remote_path || remote_path.startsWith('/') : !remote_path.startsWith('/'))
    || (username !== null && (typeof username !== 'string' || !username.trim()
      || username.startsWith('-') || /[:/@\p{Cc}\p{Cs}]/u.test(username)
      || (protocol !== 'smb' && username.includes('\\'))))
    || (port !== null && (typeof port !== 'number' || !Number.isInteger(port) || port < 1 || port > 65535))
    || (protocol === 'nfs' && (port !== null || username !== null))
    || typeof map_drive !== 'boolean') {
    return null;
  }

  return {
    protocol,
    host: host.toLowerCase(),
    remote_path,
    username,
    port,
    map_drive,
  };
}

export function networkLocationKey(location: NetworkLocation): string {
  return JSON.stringify([
    location.protocol,
    location.host,
    location.port,
    location.username,
    location.remote_path,
    location.map_drive,
  ]);
}

function bracketHost(host: string): string {
  return host.includes(':') ? `[${host}]` : host;
}

function encodeUrlField(value: string): string {
  return encodeURIComponent(value).replace(/[!'()*]/g, character => `%${character.charCodeAt(0).toString(16).toUpperCase()}`);
}

export function networkLocationUri(location: NetworkLocation): string {
  const host = bracketHost(location.host);
  const port = location.port === null ? '' : `:${location.port}`;
  const path = location.remote_path.replace(/^\//, '').split('/').map(encodeUrlField).join('/');
  const username = location.username ?? '';
  const domainEnd = location.protocol === 'smb' ? username.indexOf('\\') : -1;
  const user = domainEnd === -1
    ? encodeUrlField(username)
    : `${encodeUrlField(username.slice(0, domainEnd))};${encodeUrlField(username.slice(domainEnd + 1))}`;

  return `${location.protocol}://${user ? `${user}@` : ''}${host}${port}/${path}`;
}

export function isConnectedNetworkLocation(location: NetworkLocation, uri: string | null | undefined, isWindows: boolean): boolean {
  if (isWindows && location.protocol === 'smb') {
    if (!uri || (location.port && location.port !== 445)) {
      return false;
    }

    try {
      const connected = new URL(uri);
      return connected.protocol === 'smb:'
        && connected.hostname.toLowerCase() === bracketHost(location.host.toLowerCase())
        && decodeURIComponent(connected.pathname.split('/')[1] ?? '').toLowerCase() === location.remote_path.split('/')[0].toLowerCase();
    }
    catch {
      return false;
    }
  }

  return uri === networkLocationUri(location);
}

export function networkLocationLabel(location: NetworkLocation): string {
  if (location.protocol === 'sftp') {
    const user = location.username ? `${location.username}@` : '';
    const port = location.port && location.port !== 22 ? `:${location.port}` : '';
    return `${user}${bracketHost(location.host)}${port} (SFTP)`;
  }

  const name = location.protocol === 'smb'
    ? location.remote_path.split('/')[0]
    : location.remote_path.replace(/\/+$/, '').split('/').at(-1) || '/';
  return `${name} (${location.host})`;
}
