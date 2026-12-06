// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import type { RouteLocationNormalized } from 'vue-router';
import {
  getLastRouteFromLocation,
  getStartupRouteLocation,
  isRestorableRouteName,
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
  it('recognizes restorable main pages', () => {
    expect(isRestorableRouteName('home')).toBe(true);
    expect(isRestorableRouteName('navigator')).toBe(true);
    expect(isRestorableRouteName('dashboard')).toBe(true);
    expect(isRestorableRouteName('settings')).toBe(true);
    expect(isRestorableRouteName('extensions')).toBe(false);
    expect(isRestorableRouteName('quick-view')).toBe(false);
    expect(isRestorableRouteName('print-view')).toBe(false);
  });

  it('reads a main page from the current route', () => {
    expect(getLastRouteFromLocation(createRoute('settings'))).toEqual({
      name: 'settings',
    });
  });

  it('ignores auxiliary window routes', () => {
    expect(getLastRouteFromLocation(createRoute('quick-view'))).toBeNull();
  });

  it('does not push a route when the last page is Home', () => {
    expect(getStartupRouteLocation({
      name: 'home',
    })).toBeNull();
  });

  it('returns a router location for a saved main page', () => {
    expect(getStartupRouteLocation({
      name: 'settings',
    })).toEqual({
      name: 'settings',
    });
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

  it('resolves the last-page startup option from the saved route', () => {
    expect(resolveStartupRouteLocation('last', {
      name: 'settings',
    })).toEqual({
      name: 'settings',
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
