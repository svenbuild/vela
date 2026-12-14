// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { markRaw } from 'vue';
import { useI18n } from 'vue-i18n';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { useRouter } from 'vue-router';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import {
  openNavigatorContainingDirectory,
  openNavigatorPath,
} from '@/utils/open-navigator-directory';
import { openPathDefault } from '@/utils/open-path-default';
import { resolveNavigableItemTarget } from '@/utils/resolve-navigable-item-target';

export function useItemOpener() {
  const router = useRouter();
  const { t } = useI18n();
  const userStatsStore = useUserStatsStore();

  async function openItem(path: string, isFile: boolean) {
    try {
      const navigableItemTarget = await resolveNavigableItemTarget(path, isFile);

      if (!navigableItemTarget.opensAsFile) {
        openNavigatorPath(router, navigableItemTarget.targetPath);
        return;
      }

      if (!await openPathDefault(navigableItemTarget.targetPath)) return;
      await userStatsStore.recordItemOpen(navigableItemTarget.targetPath, true);
    }
    catch (error) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('fileBrowser.actions.open'),
            description: String(error),
          },
        },
      });
    }
  }

  function openContainingFolder(path: string) {
    openNavigatorContainingDirectory(router, path);
  }

  return {
    openItem,
    openContainingFolder,
  };
}
