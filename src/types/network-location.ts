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
};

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

export function networkLocationLabel(location: NetworkLocation): string {
  const host = location.host.includes(':') ? `[${location.host}]` : location.host;
  const port = location.port === null ? '' : `:${location.port}`;
  const path = location.remote_path.startsWith('/') ? location.remote_path : `/${location.remote_path}`;
  const user = location.username ? `${location.username}@` : '';

  return `${location.protocol}://${user}${host}${port}${path}`;
}
