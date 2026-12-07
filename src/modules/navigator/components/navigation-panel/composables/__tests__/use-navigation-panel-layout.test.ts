// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';

const {
  isSmallScreenMock,
  userSettingsMock,
  setUserSettingMock,
} = vi.hoisted(() => ({
  isSmallScreenMock: { value: false },
  userSettingsMock: {
    navigator: {
      navigationPanel: {
        show: false,
        widthPx: null as number | null,
      },
    },
  },
  setUserSettingMock: vi.fn(),
}));

vi.mock('@/composables/use-responsive-query', () => ({
  useIsSmallScreen: () => isSmallScreenMock,
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: userSettingsMock,
    set: setUserSettingMock,
  }),
}));

import { useNavigationPanelLayout } from '../use-navigation-panel-layout';

describe('useNavigationPanelLayout', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    isSmallScreenMock.value = false;
    userSettingsMock.navigator.navigationPanel.show = false;
    userSettingsMock.navigator.navigationPanel.widthPx = null;
    setUserSettingMock.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('restores an open panel at the saved width', () => {
    userSettingsMock.navigator.navigationPanel.show = true;
    userSettingsMock.navigator.navigationPanel.widthPx = 320;

    const layout = useNavigationPanelLayout();

    expect(layout.showNavigationPanel.value).toBe(true);
    expect(layout.navigationPanelSlideVisible.value).toBe(true);
    expect(layout.navigationPanelUsesFixedWidth.value).toBe(false);
    expect(layout.navigationPanelWidthPx.value).toBe(320);
  });

  it('ignores toggles while the panel is animating', () => {
    const layout = useNavigationPanelLayout();

    layout.toggleNavigationPanel();
    layout.toggleNavigationPanel();

    expect(layout.navigationPanelSlideVisible.value).toBe(true);
    expect(setUserSettingMock).toHaveBeenCalledTimes(1);
  });

  it('settles a running transition when disposed', () => {
    userSettingsMock.navigator.navigationPanel.show = true;
    const layout = useNavigationPanelLayout();

    layout.toggleNavigationPanel();
    layout.disposeNavigationPanelLayout();

    expect(layout.showNavigationPanel.value).toBe(false);
    expect(layout.isNavigationPanelVisibilityAnimating.value).toBe(false);
  });

  it('does not save a collapsed width', () => {
    const layout = useNavigationPanelLayout();

    layout.persistNavigationPanelWidth();

    expect(setUserSettingMock).not.toHaveBeenCalled();
  });
});
