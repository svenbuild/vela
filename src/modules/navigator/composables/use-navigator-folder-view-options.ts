// SPDX-License-Identifier: GPL-3.0-or-later

import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useNavigatorFolderSettings } from '@/modules/navigator/composables/use-navigator-folder-settings';
import { NAVIGATOR_GROUPING_OPTIONS } from '@/modules/navigator/utils/navigator-grouping-options';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import type { NavigatorFolderSettingsPatch } from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { isNavigatorGrouping } from '@/types/user-settings';
import { canonicalizePath } from '@/utils/normalize-path';

/** The folder settings plus the layout and grouping changes shared by the folder options menu and the folder context menu. */
export function useNavigatorFolderViewOptions(getPath: () => string) {
  const { t } = useI18n();
  const folderSettings = useNavigatorFolderSettings(getPath);
  const groupingOptions = computed(() => NAVIGATOR_GROUPING_OPTIONS.map(option => ({
    value: option.value,
    label: t(option.labelKey),
  })));

  async function persistFolderPatch(patch: NavigatorFolderSettingsPatch) {
    if (!canonicalizePath(getPath())) {
      return;
    }

    await persistNavigatorOptions({ folder: getPath() }, patch);
  }

  async function setLayout(value: unknown) {
    if (value === 'list' || value === 'grid') {
      await persistFolderPatch({ layout: value });
    }
  }

  async function setGrouping(value: unknown) {
    if (isNavigatorGrouping(value)) {
      await persistFolderPatch({ grouping: value });
    }
  }

  return {
    ...folderSettings,
    groupingOptions,
    persistFolderPatch,
    setLayout,
    setGrouping,
  };
}
