<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">

;
</script>

<template>
  <div
    class="vela-ui-dialog-header"
    :class="[$attrs.class]"
  >
    <slot />
  </div>
</template>

<style>
.vela-ui-dialog-header {
  display: flex;
  flex-direction: column;
  gap: 0.375rem;
  text-align: center;
}

@media (width >= 640px) {
  .vela-ui-dialog-header {
    text-align: left;
  }
}
</style>
