<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { DotLoader } from '@/components/ui/dot-loader';
</script>

<template>
  <div
    class="file-browser-loading"
    data-e2e-root="file-browser-loading"
  >
    <DotLoader
      variant="read"
      :size="32"
    />
  </div>
</template>

<style scoped>
.file-browser-loading {
  align-items: center;
  justify-content: center;
}
</style>
