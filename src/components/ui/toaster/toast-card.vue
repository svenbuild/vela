<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<template>
  <div class="sigma-ui-toast-card">
    <slot />
  </div>
</template>

<style>
.sigma-ui-toast-card {
  display: flex;
  width: 100%;
  box-sizing: border-box;
  flex-direction: column;
  padding: var(--vela-space-6);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-menu);
  background-color: var(--vela-surface);
  gap: var(--vela-space-2);
  transition: background-color var(--vela-dur) var(--vela-ease);
}
</style>
