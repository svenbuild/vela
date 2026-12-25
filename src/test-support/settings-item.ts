// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

/** Takes the place of the real row when a test mocks `@/modules/settings` with this file. */
export const SettingsItem = {
  props: ['title', 'description', 'icon'],
  template: `
    <section class="settings-view-item" :data-description="description">
      <slot name="title-suffix" />
      <slot />
    </section>
  `,
};
