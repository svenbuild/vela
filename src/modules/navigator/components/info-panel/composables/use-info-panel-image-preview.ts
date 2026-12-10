// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  computed,
  ref,
  toValue,
  watch,
  type MaybeRefOrGetter,
} from 'vue';
import { convertFileSrc } from '@tauri-apps/api/core';
import { isImageFile as checkIsImage } from '@/modules/navigator/components/file-browser/utils';
import { useDevicePixelPreviewSize } from '@/modules/navigator/composables/use-device-pixel-preview-size';
import { useImageThumbnails } from '@/modules/navigator/components/file-browser/composables/use-image-thumbnails';
import { useNavigatorImageThumbnails } from '@/modules/navigator/composables/use-navigator-image-thumbnails';
import {
  resolveImageDisplaySrc,
  shouldUseImageThumbnail,
} from '@/modules/navigator/utils/resolve-image-display-src';
import { determineFileType } from '@/stores/runtime/quick-view';
import { getParentDirectory } from '@/utils/normalize-path';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { DirEntry } from '@/types/dir-entry';

const DEFAULT_INFO_PANEL_THUMBNAIL_SIZE = {
  width: 560,
  height: 360,
};

export function useInfoPanelImagePreview(
  selectedEntry: MaybeRefOrGetter<DirEntry | null>,
  options: {
    // A PDF page is rendered only once this is true, so arrowing past PDFs renders nothing.
    pdfPreviewReady?: MaybeRefOrGetter<boolean>;
    // The same for the thumbnail of other files (CAD, Office and the like).
    otherPreviewReady?: MaybeRefOrGetter<boolean>;
  } = {},
) {
  // Its own queue: the file the user looks at must not wait for the grid tiles.
  const { getImageThumbnail, clearFailedThumbnails, findLoadedThumbnail } = useImageThumbnails({ first: true });
  // The grid's thumbnails: shown at once while the sharp preview of the file loads.
  const gridThumbnails = useNavigatorImageThumbnails();
  const userSettingsStore = useUserSettingsStore();

  // Like the grid: a failed preview is tried again once the user enters another folder.
  watch(
    () => {
      const path = toValue(selectedEntry)?.path;
      return path ? getParentDirectory(path) : '';
    },
    clearFailedThumbnails,
  );

  const isImageFile = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry) {
      return false;
    }

    return checkIsImage(entry);
  });

  const isPdfFile = computed(() => {
    const entry = toValue(selectedEntry);

    return Boolean(entry?.path && !entry.is_dir && determineFileType(entry.path) === 'pdf');
  });

  const isOtherFile = computed(() => {
    const entry = toValue(selectedEntry);

    return Boolean(entry?.path && !entry.is_dir && determineFileType(entry.path) === 'unsupported');
  });

  const showFullSizeImagePreview = computed(
    () => userSettingsStore.userSettings.navigator.infoPanel.showFullSizeImagePreview,
  );

  const usesThumbnailImagePreview = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry || !isImageFile.value) {
      return false;
    }

    return shouldUseImageThumbnail(entry, showFullSizeImagePreview.value);
  });

  const previewRef = ref<HTMLElement | null>(null);

  const { previewSize } = useDevicePixelPreviewSize({
    previewRef,
    defaultSize: DEFAULT_INFO_PANEL_THUMBNAIL_SIZE,
    enabled: () => usesThumbnailImagePreview.value || isPdfFile.value || isOtherFile.value,
  });

  const mediaSrc = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry?.path) {
      return '';
    }

    return convertFileSrc(entry.path);
  });

  const loadedPreviewSrc = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry?.path || entry.is_dir) {
      return '';
    }

    return findLoadedThumbnail(entry) ?? gridThumbnails.findLoadedThumbnail(entry) ?? '';
  });

  const imageThumbnailMaxDimension = computed(
    () => Math.max(previewSize.value.width, previewSize.value.height),
  );

  const imagePreviewSrc = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry?.path || !isImageFile.value) {
      return '';
    }

    return resolveImageDisplaySrc({
      entry,
      preferOriginal: showFullSizeImagePreview.value,
      originalSrc: mediaSrc.value,
      maxDimension: imageThumbnailMaxDimension.value,
      getThumbnail: getImageThumbnail,
    }) || loadedPreviewSrc.value;
  });

  // Page 1 as a picture from the thumbnail service: it cannot be edited and loads no PDF viewer.
  const pdfPreviewSrc = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry || !isPdfFile.value) {
      return '';
    }

    if (toValue(options.pdfPreviewReady) === false) {
      return loadedPreviewSrc.value;
    }

    return getImageThumbnail(entry, imageThumbnailMaxDimension.value) || loadedPreviewSrc.value;
  });

  const otherPreviewSrc = computed(() => {
    const entry = toValue(selectedEntry);

    if (!entry || !isOtherFile.value) {
      return '';
    }

    if (!toValue(options.otherPreviewReady)) {
      return loadedPreviewSrc.value;
    }

    return getImageThumbnail(entry, imageThumbnailMaxDimension.value) || loadedPreviewSrc.value;
  });

  return {
    previewRef,
    isImageFile,
    isPdfFile,
    imagePreviewSrc,
    pdfPreviewSrc,
    otherPreviewSrc,
    usesThumbnailImagePreview,
  };
}
