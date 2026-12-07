<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
</script>

<template>
  <div
    class="vela-ui-dialog-footer"
    :class="[$attrs.class]"
  >
    <slot />
  </div>
</template>

<style>
.vela-ui-dialog-footer {
  display: flex;
  flex-direction: column-reverse;
}

@media (width >= 640px) {
  .vela-ui-dialog-footer {
    flex-direction: row;
    justify-content: flex-end;
    gap: 0.5rem;
  }
}
</style>
