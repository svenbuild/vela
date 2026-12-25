<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<template>
  <span
    class="vela-ui-command-shortcut"
  >
    <slot />
  </span>
</template>

<style>
.vela-ui-command-shortcut {
  color: hsl(var(--muted-foreground));
  font-size: 0.75rem;
  letter-spacing: 0.1em;
  line-height: 1rem;
  margin-inline-start: auto;
}
</style>
