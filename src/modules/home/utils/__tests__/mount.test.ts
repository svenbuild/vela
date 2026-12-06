// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const { invokeMock, refreshDrivesMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  refreshDrivesMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@/modules/home/composables/use-drives', () => ({
  refreshDrives: refreshDrivesMock,
}));

import { mountNetworkShare, networkLocationFromForm, parsePort, type NetworkShareForm } from '../mount';

function createForm(overrides: Partial<NetworkShareForm> = {}): NetworkShareForm {
  return {
    protocol: 'smb',
    host: ' nas.local ',
    port: '',
    username: '',
    remotePath: ' media ',
    remember: false,
    mapDrive: false,
    ...overrides,
  };
}

describe('parsePort', () => {
  it('accepts an empty port as the protocol default', () => {
    expect(parsePort('  ')).toEqual({
      port: null,
      isValid: true,
    });
  });

  it('accepts ports in range', () => {
    expect(parsePort('2222')).toEqual({
      port: 2222,
      isValid: true,
    });
  });

  it.each(['0', '65536', '22a', '-1', '2.5'])('rejects %s', (portText) => {
    expect(parsePort(portText).isValid).toBe(false);
  });
});

describe('networkLocationFromForm', () => {
  it('keeps only connection settings for the request', () => {
    expect(networkLocationFromForm(createForm({
      remember: true,
      mapDrive: true,
    }))).toEqual({
      protocol: 'smb',
      host: 'nas.local',
      port: null,
      username: null,
      remote_path: ' media ',
      map_drive: true,
    });
  });

  it('ignores previous user and port fields for NFS', () => {
    expect(networkLocationFromForm(createForm({
      protocol: 'nfs',
      port: '2049',
      username: 'alice',
    }))).toMatchObject({
      port: null,
      username: null,
    });
  });
});

describe('mountNetworkShare', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    refreshDrivesMock.mockReset();
  });

  it('returns the path while the drive refresh is still pending', async () => {
    const location = networkLocationFromForm(createForm());
    const connection = {
      path: 'Z:/',
      location,
    };
    invokeMock.mockResolvedValue(connection);
    refreshDrivesMock.mockReturnValue(new Promise(() => {}));

    await expect(mountNetworkShare(location)).resolves.toEqual(connection);
    expect(refreshDrivesMock).toHaveBeenCalledOnce();
  });

  it('returns the canonical location and mount point even if the drive list fails to refresh', async () => {
    const location = networkLocationFromForm(createForm());
    const connection = {
      path: 'Z:/',
      location,
    };
    invokeMock.mockResolvedValue(connection);
    refreshDrivesMock.mockRejectedValue(new Error('busy'));
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});

    await expect(mountNetworkShare(location)).resolves.toEqual(connection);
    expect(invokeMock).toHaveBeenCalledWith('mount_network_share', {
      location,
      requestId: expect.any(String),
    });
    consoleError.mockRestore();
  });

  it('cancels the same backend request and ignores a late success', async () => {
    const location = networkLocationFromForm(createForm());
    const controller = new AbortController();
    invokeMock.mockResolvedValueOnce({
      path: 'Z:/',
      location,
    }).mockResolvedValue(undefined);

    const pending = mountNetworkShare(location, controller.signal);
    controller.abort();

    await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    expect(invokeMock).toHaveBeenLastCalledWith('cancel_network_connection', {
      requestId: invokeMock.mock.calls[0][1].requestId,
    });
    expect(refreshDrivesMock).not.toHaveBeenCalled();
  });
});
