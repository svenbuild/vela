<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { reactiveOmit } from '@vueuse/core';
import { useForwardPropsEmits } from 'reka-ui';
import type { DialogRootEmits, DialogRootProps } from 'reka-ui';
import Command from './command.vue';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';

type CommandDialogProps = DialogRootProps & {
  commandIgnoreFilter?: boolean;
  commandResetSearchTermOnBlur?: boolean;
  commandResetSearchTermOnSelect?: boolean;
  accessibleTitle?: string;
  accessibleDescription?: string;
};

const props = withDefaults(defineProps<CommandDialogProps>(), {
  accessibleTitle: undefined,
  accessibleDescription: undefined,
});
const emits = defineEmits<DialogRootEmits & { closeAutoFocus: [event: Event] }>();

const delegatedDialogProps = reactiveOmit(
  props,
  'commandIgnoreFilter',
  'commandResetSearchTermOnBlur',
  'commandResetSearchTermOnSelect',
  'accessibleTitle',
  'accessibleDescription',
);
const forwardedWithContentEvents = useForwardPropsEmits(delegatedDialogProps, emits);
// closeAutoFocus belongs to the content, the rest goes to the dialog root.
const forwarded = computed(() => Object.fromEntries(
  Object.entries(forwardedWithContentEvents.value).filter(([key]) => key !== 'onCloseAutoFocus'),
));

const { t } = useI18n();

const resolvedAccessibleTitle = computed(() =>
  props.accessibleTitle ?? t('commandPalette.accessibleDialogTitle'),
);

const resolvedAccessibleDescription = computed(() =>
  props.accessibleDescription ?? t('commandPalette.accessibleDialogDescription'),
);

const commandComboboxBindings = computed(() => ({
  ...(props.commandIgnoreFilter ? { ignoreFilter: true } : {}),
  ...(props.commandResetSearchTermOnBlur !== undefined
    ? { resetSearchTermOnBlur: props.commandResetSearchTermOnBlur }
    : {}),
  ...(props.commandResetSearchTermOnSelect !== undefined
    ? { resetSearchTermOnSelect: props.commandResetSearchTermOnSelect }
    : {}),
}));
</script>

<template>
  <Dialog v-bind="forwarded">
    <DialogContent
      class="vela-ui-command-dialog"
      @close-auto-focus="emits('closeAutoFocus', $event)"
    >
      <DialogTitle class="vela-ui-command-dialog__visually-hidden">
        {{ resolvedAccessibleTitle }}
      </DialogTitle>
      <DialogDescription class="vela-ui-command-dialog__visually-hidden">
        {{ resolvedAccessibleDescription }}
      </DialogDescription>
      <Command
        class="vela-ui-command-dialog__command"
        v-bind="commandComboboxBindings"
      >
        <slot />
      </Command>
    </DialogContent>
  </Dialog>
</template>

<style>
.vela-ui-command-dialog__visually-hidden {
  position: absolute;
  overflow: hidden;
  width: 1px;
  height: 1px;
  padding: 0;
  border-width: 0;
  margin: -1px;
  clip-path: inset(50%);
  white-space: nowrap;
}

.vela-ui-command-dialog {
  overflow: hidden;
  padding: 0;
  box-shadow: var(--shadow-lg);
}

.vela-ui-command-dialog:focus-visible {
  outline: none;
}

.vela-ui-command-dialog > .vela-ui-dialog-close {
  display: none;
}

.vela-ui-command-dialog__command [cmdk-input-wrapper] svg {
  width: 1.25rem;
  height: 1.25rem;
}

</style>
