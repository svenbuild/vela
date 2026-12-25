<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<template>
  <span
    class="vela-ui-context-menu-shortcut"
  >
    <slot />
  </span>
</template>

<style>
.vela-ui-context-menu-shortcut {
  color: var(--vela-grey);
  font: var(--vela-label) var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  margin-inline-start: auto;
  padding-inline-start: var(--vela-space-6);
  text-transform: uppercase;
}
</style>
