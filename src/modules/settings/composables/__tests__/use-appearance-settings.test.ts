// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { reactive } from 'vue';
import { describe, expect, it, vi } from 'vitest';
import { createDefaultAppearance } from '@/modules/appearance';

const store = reactive({
  userSettings: { appearance: createDefaultAppearance() },
  setUserSettingsStorage: vi.fn(async () => {}),
});

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => store,
}));

const { useAppearanceSettings } = await import('@/modules/settings/composables/use-appearance-settings');

describe('useSlider', () => {
  it('saves the value the commit carries, also before the model was updated (keyboard)', () => {
    const { useSlider } = useAppearanceSettings();
    const gap = useSlider('gap');

    gap.commit([9]);

    expect(store.userSettings.appearance.gap).toBe(9);
    expect(store.setUserSettingsStorage).toHaveBeenCalledWith('appearance.gap', 9);
  });
});
