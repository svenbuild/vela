// SPDX-License-Identifier: GPL-3.0-or-later

import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { NAVIGATOR_VIEW_MODE_OPTIONS } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import { useNavigatorFolderSettings } from '@/modules/navigator/composables/use-navigator-folder-settings';
import { NAVIGATOR_GROUPING_OPTIONS } from '@/modules/navigator/utils/navigator-grouping-options';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import type { NavigatorFolderSettingsPatch } from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { isNavigatorGrouping, isNavigatorViewMode } from '@/types/user-settings';
import { canonicalizePath } from '@/utils/normalize-path';

export function useNavigatorFolderViewOptions(getPath: () => string) {
  const { t } = useI18n();
  const folderSettings = useNavigatorFolderSettings(getPath);
  const viewModeOptions = computed(() => NAVIGATOR_VIEW_MODE_OPTIONS.map(option => ({
    value: option.value,
    label: t(option.labelKey),
  })));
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

  async function setViewMode(value: unknown) {
    if (isNavigatorViewMode(value)) {
      await persistFolderPatch({ viewMode: value });
    }
  }

  async function setGrouping(value: unknown) {
    if (isNavigatorGrouping(value)) {
      await persistFolderPatch({ grouping: value });
    }
  }

  return {
    ...folderSettings,
    viewModeOptions,
    groupingOptions,
    persistFolderPatch,
    setViewMode,
    setGrouping,
  };
}
