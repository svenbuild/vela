<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
defineProps<{
  query: string;
  miss: boolean;
}>();
</script>

<template>
  <i18n-t
    keypath="fileBrowser.typeaheadHint"
    tag="span"
    class="file-browser-typeahead-hint"
    :class="{ 'file-browser-typeahead-hint--miss': miss }"
    role="status"
  >
    <template #query>
      <span class="file-browser-typeahead-hint__query">{{ query }}</span>
    </template>
  </i18n-t>
</template>

<style scoped>
.file-browser-typeahead-hint {
  overflow: hidden;
  min-width: 0;

  /* In a narrow status bar the selection text gives way first, this hint last. */
  flex-shrink: 0.2;
  color: var(--vela-fg);
  text-overflow: ellipsis;
  white-space: pre;
}

.file-browser-typeahead-hint--miss {
  color: var(--vela-red);
}

/* The typed text keeps its case, the status line around it is upper case. */
.file-browser-typeahead-hint__query {
  text-transform: none;
}
</style>
