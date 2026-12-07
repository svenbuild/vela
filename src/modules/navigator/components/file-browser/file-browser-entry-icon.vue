<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import type { Component } from 'vue';
import { FileIcon, FolderIcon } from '@lucide/vue';
import type { DirEntry } from '@/types/dir-entry';
import { useNavigatorItemIcon } from '@/composables/use-navigator-item-icon';
import { getFileTypeGroup } from './utils';

// Glyph icons (docs/design/README.md, Icons): stroke 1.7, from 32 px the line stays 1.7 px,
// and from 48 px a file shows a plain page with its extension.
const STROKE_WIDTH = 1.7;
const ABSOLUTE_STROKE_MIN_SIZE = 32;
const EXTENSION_PAGE_MIN_SIZE = 48;
const EXTENSION_LABEL_MAX_LENGTH = 4;

const props = defineProps<{
  entry: Pick<DirEntry, 'path' | 'is_dir' | 'ext' | 'drive_metadata'>;
  size: number;
  useDefaultIcon?: boolean;
}>();

const { iconSrc, fallbackIconComponent, iconRevealClass } = useNavigatorItemIcon({
  path: () => props.entry.path,
  isDir: () => props.entry.is_dir,
  extension: () => props.entry.ext,
  size: () => props.size,
  enabled: () => !props.useDefaultIcon,
  driveMetadata: () => props.entry.drive_metadata,
});

const extensionLabel = computed(() => {
  if (iconSrc.value || props.entry.is_dir || props.entry.drive_metadata || props.size < EXTENSION_PAGE_MIN_SIZE) {
    return '';
  }

  return (props.entry.ext ?? '').toUpperCase().slice(0, EXTENSION_LABEL_MAX_LENGTH);
});

// The page takes the colour of its file type group, like the small icons
const pageTypeStyle = computed(() => {
  const group = getFileTypeGroup({
    isDirectory: false,
    extension: props.entry.ext,
  });
  return group === 'other' ? undefined : { '--vela-type': `var(--vela-type-${group})` };
});

const iconComponent = computed<Component>(() => extensionLabel.value ? FileIcon : fallbackIconComponent.value);

const iconProps = computed(() => ({
  size: props.size,
  strokeWidth: STROKE_WIDTH,
  absoluteStrokeWidth: props.size >= ABSOLUTE_STROKE_MIN_SIZE,
}));
</script>

<template>
  <img
    v-if="iconSrc"
    :src="iconSrc"
    :width="props.size"
    :height="props.size"
    :draggable="false"
    :class="iconRevealClass"
  >
  <span
    v-else-if="extensionLabel"
    class="file-browser-entry-icon__page"
    :class="{ 'vela-type-icon': pageTypeStyle }"
    :style="{
      ...pageTypeStyle,
      width: `${props.size}px`,
      height: `${props.size}px`,
      fontSize: `${Math.round(props.size * 0.2)}px`,
    }"
  >
    <FileIcon v-bind="iconProps" />
    <span class="file-browser-entry-icon__extension">{{ extensionLabel }}</span>
  </span>
  <component
    :is="iconComponent"
    v-else
    v-bind="iconProps"
    :class="[iconRevealClass, { 'file-browser-entry-icon--folder': iconComponent === FolderIcon }]"
  />
</template>

<style scoped>
/* Folders are filled; on a white pill the fill drops (the row sets the variable to none). */
.file-browser-entry-icon--folder {
  fill: var(--file-browser-icon-folder-fill, var(--vela-folder));
}

.file-browser-entry-icon__page {
  position: relative;
  display: inline-flex;
  flex-shrink: 0;
}

.file-browser-entry-icon__extension {
  position: absolute;
  top: 58%;
  left: 50%;
  font-family: var(--vela-font-mono);
  font-weight: 700;
  letter-spacing: 0.04em;
  line-height: 1;
  transform: translate(-50%, -50%);
}
</style>
