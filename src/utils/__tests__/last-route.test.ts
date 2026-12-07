// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import type { RouteLocationNormalized } from 'vue-router';
import {
  getLastRouteFromLocation,
  persistLastRoute,
  resolveStartupRouteLocation,
} from '@/utils/last-route';

const { userSettingsMock, userSettingsSetMock } = vi.hoisted(() => ({
  userSettingsMock: {
    lastRoute: {
      name: 'home' as 'home' | 'navigator' | 'dashboard' | 'settings',
    },
  },
  userSettingsSetMock: vi.fn(),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: userSettingsMock,
    set: userSettingsSetMock,
  }),
}));

function createRoute(name: string): RouteLocationNormalized {
  return {
    name,
    params: {},
  } as unknown as RouteLocationNormalized;
}

describe('last-route', () => {
  it('ignores auxiliary window routes', () => {
    expect(getLastRouteFromLocation(createRoute('quick-view'))).toBeNull();
  });

  it('resolves a fixed startup page to a router location', () => {
    expect(resolveStartupRouteLocation('home', undefined)).toBeNull();
    expect(resolveStartupRouteLocation('dashboard', undefined)).toEqual({
      name: 'dashboard',
    });
    expect(resolveStartupRouteLocation('navigator', undefined)).toEqual({
      name: 'navigator',
    });
  });

  it('persists a changed restorable route', async () => {
    userSettingsSetMock.mockReset().mockResolvedValue(undefined);
    userSettingsMock.lastRoute = {
      name: 'home',
    };

    await persistLastRoute(createRoute('settings'));

    expect(userSettingsSetMock).toHaveBeenCalledWith('lastRoute', {
      name: 'settings',
    });
  });

  it('does not persist the same route twice', async () => {
    userSettingsSetMock.mockReset().mockResolvedValue(undefined);
    userSettingsMock.lastRoute = {
      name: 'settings',
    };

    await persistLastRoute(createRoute('settings'));

    expect(userSettingsSetMock).not.toHaveBeenCalled();
  });
});
