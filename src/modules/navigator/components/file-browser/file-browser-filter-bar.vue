<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, nextTick, onMounted, ref, watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { XIcon, ChevronDownIcon, FolderTreeIcon, MonitorIcon } from '@lucide/vue';
import {
  QUICK_SEARCH_PROPERTY_KEYS,
  parseQuickSearchQuery,
  toggleQuickSearchPropertyInQuery,
  type QuickSearchProperty,
} from '@/modules/navigator/components/file-browser/utils/file-browser-quick-search-query';

const props = defineProps<{
  filterQuery: string;
  includeSubfolders: boolean;
  searchThisPc: boolean;
  /** False in the drive list, which has no folder of its own to search below. */
  canIncludeSubfolders: boolean;
  focusInput: boolean;
  selectOnFocus?: boolean;
  folderName?: string;
}>();

const emit = defineEmits<{
  (event: 'update:filterQuery', value: string): void;
  (event: 'update:includeSubfolders', value: boolean): void;
  (event: 'update:searchThisPc', value: boolean): void;
  (event: 'close'): void;
  (event: 'focusList'): void;
  (event: 'filterInputFocused'): void;
}>();

const { t } = useI18n();

const rootRef = ref<HTMLElement | null>(null);
const inputRef = ref<InstanceType<typeof Input> | null>(null);
const isPropertyPanelOpen = ref(false);

const activeProperty = computed(() => parseQuickSearchQuery(props.filterQuery.trim()).property);

const propertyLabelKeys: Record<QuickSearchProperty, string> = {
  name: 'fileBrowser.name',
  size: 'fileBrowser.size',
  items: 'fileBrowser.items',
  modified: 'fileBrowser.modified',
  created: 'created',
  accessed: 'accessed',
  path: 'path',
  mime: 'type',
};

async function focusInputIfRequested() {
  if (!props.focusInput) {
    return;
  }

  await nextTick();
  const input = inputRef.value?.$el as HTMLInputElement | undefined;
  input?.focus();

  if (props.selectOnFocus && props.filterQuery) {
    input?.select();
  }

  emit('filterInputFocused');
}

onMounted(focusInputIfRequested);
watch(() => props.focusInput, focusInputIfRequested);

function handleInputKeydown(event: KeyboardEvent) {
  // While an IME composes, Down and Enter pick and confirm its candidates.
  if (event.isComposing) {
    return;
  }

  if (event.key === 'ArrowDown' || event.key === 'Enter') {
    event.preventDefault();
    emit('focusList');
  }
}

// An empty filter closes when focus leaves the bar; one with text stays until Esc or ×.
function handleFocusOut(event: FocusEvent) {
  const next = event.relatedTarget as Node | null;

  if (next && rootRef.value?.contains(next)) {
    return;
  }

  if (!props.filterQuery) {
    emit('close');
  }
}

function refocusInput() {
  inputRef.value?.$el?.focus();
}

// Buttons in the bar hand the focus back to the input, so typing goes on into the filter.
function toggleSubfolders() {
  emit('update:includeSubfolders', !props.includeSubfolders);
  refocusInput();
}

function toggleThisPc() {
  emit('update:searchThisPc', !props.searchThisPc);
  refocusInput();
}

function togglePropertyPanel() {
  isPropertyPanelOpen.value = !isPropertyPanelOpen.value;
  refocusInput();
}

function selectProperty(property: QuickSearchProperty) {
  emit('update:filterQuery', toggleQuickSearchPropertyInQuery(props.filterQuery, property));
  refocusInput();
}
</script>

<template>
  <div
    ref="rootRef"
    class="file-browser-filter-bar"
    @focusout="handleFocusOut"
  >
    <div class="file-browser-filter-bar__row">
      <span class="file-browser-filter-bar__label">{{ t('filter.filter') }}</span>
      <Input
        ref="inputRef"
        :model-value="filterQuery"
        :placeholder="searchThisPc
          ? t('fileBrowser.searchThisPc')
          : t('fileBrowser.filterFolder', { name: folderName || '' })"
        class="file-browser-filter-bar__input"
        @update:model-value="emit('update:filterQuery', String($event ?? ''))"
        @keydown="handleInputKeydown"
      />
      <Tooltip>
        <TooltipTrigger as-child>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            class="file-browser-filter-bar__button"
            :class="{ 'file-browser-filter-bar__button--active': includeSubfolders || searchThisPc }"
            :aria-pressed="includeSubfolders || searchThisPc"
            :aria-label="t('fileBrowser.filterIncludeSubfolders')"
            :disabled="searchThisPc || !canIncludeSubfolders"
            @click="toggleSubfolders"
          >
            <FolderTreeIcon :size="16" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {{ t('fileBrowser.filterIncludeSubfolders') }}
        </TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger as-child>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            class="file-browser-filter-bar__button"
            :class="{ 'file-browser-filter-bar__button--active': searchThisPc }"
            :aria-pressed="searchThisPc"
            :aria-label="t('fileBrowser.filterThisPc')"
            @click="toggleThisPc"
          >
            <MonitorIcon :size="16" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {{ t('fileBrowser.filterThisPc') }}
        </TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger as-child>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            class="file-browser-filter-bar__button"
            :class="{ 'file-browser-filter-bar__button--active': isPropertyPanelOpen }"
            :aria-expanded="isPropertyPanelOpen"
            :aria-label="t('fileBrowser.quickSearchFilterByColumn')"
            @click="togglePropertyPanel"
          >
            <ChevronDownIcon
              class="file-browser-filter-bar__chevron"
              :class="{ 'file-browser-filter-bar__chevron--open': isPropertyPanelOpen }"
              :size="16"
            />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {{ t('fileBrowser.quickSearchFilterByColumn') }}
        </TooltipContent>
      </Tooltip>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        class="file-browser-filter-bar__button"
        :aria-label="t('clearSearchField')"
        @click="emit('close')"
      >
        <XIcon :size="14" />
      </Button>
    </div>
    <div
      v-if="isPropertyPanelOpen"
      class="file-browser-filter-bar__properties"
      role="group"
      :aria-label="t('fileBrowser.quickSearchFilterByColumn')"
    >
      <Tooltip
        v-for="property in QUICK_SEARCH_PROPERTY_KEYS"
        :key="property"
      >
        <TooltipTrigger as-child>
          <Button
            type="button"
            size="xs"
            variant="outline"
            :class="[
              'file-browser-filter-bar__property',
              { 'file-browser-filter-bar__property--active': activeProperty === property },
            ]"
            @click="selectProperty(property)"
          >
            {{ t(propertyLabelKeys[property]) }}
          </Button>
        </TooltipTrigger>
        <TooltipContent
          side="bottom"
          class="file-browser-filter-bar__property-tooltip"
        >
          {{ t(`fileBrowser.quickSearchPropertyTooltip.${property}`) }}
        </TooltipContent>
      </Tooltip>
    </div>
  </div>
</template>

<style scoped>
.file-browser-filter-bar {
  padding: var(--vela-space-2) var(--vela-space-3);
  border-bottom: var(--vela-border) solid var(--vela-line);
}

.file-browser-filter-bar__row {
  display: flex;
  align-items: center;
  gap: var(--vela-space-3);
}

.file-browser-filter-bar__label {
  color: var(--vela-grey);
  font: var(--vela-label) var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  padding-inline: var(--vela-space-3);
  text-transform: uppercase;
}

.file-browser-filter-bar__input {
  min-width: 0;
  height: var(--vela-control);
  flex: 1 1 auto;
}

.file-browser-filter-bar__button {
  width: var(--vela-control);
  height: var(--vela-control);
  flex-shrink: 0;
}

.file-browser-filter-bar__button--active {
  background-color: var(--vela-s2);
}

.file-browser-filter-bar__chevron {
  transition: transform var(--vela-dur) var(--vela-ease);
}

.file-browser-filter-bar__chevron--open {
  transform: rotate(180deg);
}

.file-browser-filter-bar__properties {
  display: flex;
  flex-wrap: wrap;
  padding-top: var(--vela-space-3);
  gap: var(--vela-space-3);
}

.file-browser-filter-bar__property--active,
.file-browser-filter-bar__property--active:hover {
  background-color: var(--vela-fg);
  color: var(--vela-ink);
}
</style>

<style>
.file-browser-filter-bar__property-tooltip.vela-ui-tooltip-content {
  max-width: 18rem;
  line-height: 1.35;
}
</style>
