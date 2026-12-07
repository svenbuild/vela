<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

<script setup lang="ts">
import {
  computed, onMounted, onScopeDispose, ref, shallowRef, watch,
} from 'vue';
import { CopyIcon, FilesIcon, LoaderCircleIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useRenameItem } from '@/composables/use-rename-item';
import { systemDrives } from '@/stores/runtime/system-drives';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { getDirEntryKindLabel } from '@/utils/dir-entry-kind';
import { getEntryActionPolicy } from '@/utils/entry-action-policy';
import {
  FILE_PROPERTIES_CHANGED,
  getFileProperties,
  getPropertiesMetadata,
  setFileExecutable,
  setFilePermissions,
  type FileProperties,
  type PropertiesMetadata,
} from '@/utils/file-properties';
import { isSameOrDescendantPath } from '@/utils/normalize-path';
import { isValidFileName } from '@/utils/is-valid-file-name';
import { formatAbsoluteDateDisplay, formatRelativeDateDisplay } from '@/utils/relative-date-display';
import FileBrowserEntryIcon from '../file-browser/file-browser-entry-icon.vue';
import {
  canApplyExecutableOnly, changeMode, executeMask, formatOctalMode, permissionBits, permissionClasses,
} from './permission-mode';
import { formatPropertySize, summarizeProperties } from './properties-summary';
import { usePropertiesFolderSizes } from './use-properties-folder-sizes';

const props = defineProps<{
  id: number;
  paths: string[];
}>();
const emit = defineEmits<{ close: [id: number] }>();

const { t, locale } = useI18n();
const settings = useUserSettingsStore();
const renameItem = useRenameItem();
const folders = usePropertiesFolderSizes();
const { scanning, cancelled, incomplete } = folders;

const open = ref(true);
const tab = ref('general');
const entries = shallowRef<PropertiesMetadata[]>([]);
const loadErrors = ref<string[]>([]);
const loading = ref(true);
const name = ref('');
const properties = shallowRef<FileProperties>();
const mode = ref(0);
const applying = ref(false);
const permissionsError = ref('');
const permissionsLoading = ref(false);
const applyError = ref('');
const copyState = ref('');
const referenceNowMs = Date.now();
let disposed = false;

const count = props.paths.length;
const previousFocus = document.activeElement;
const entry = computed(() => count === 1 ? entries.value[0] : undefined);
const iconEntry = computed(() => entry.value && {
  ...entry.value,
  is_dir: entry.value.isDir,
  link_type: entry.value.linkTarget === null ? null : 'symlink' as const,
});
const summary = computed(() => summarizeProperties(props.paths, entries.value, folders.sizes.value));
const drive = computed(() => {
  const path = entry.value?.path;

  return path && systemDrives.value.reduce<(typeof systemDrives.value)[number] | undefined>((closest, drive) =>
    drive.is_mounted && isSameOrDescendantPath(path, drive.path) && (!closest || drive.path.length > closest.path.length)
      ? drive
      : closest, undefined);
});
const canRename = computed(() => !!entry.value && getEntryActionPolicy(entry.value.path, 'linux') === 'normal');
const renameChanged = computed(() => {
  const original = entry.value?.name;
  return canRename.value && name.value !== original && name.value.trim() !== original;
});
const invalidName = computed(() => renameChanged.value && !isValidFileName(name.value.trim()));
const canChangeMode = computed(() => !!properties.value?.canChangePermissions && entry.value?.linkTarget === null);
const modeChanged = computed(() => canChangeMode.value && mode.value !== properties.value?.mode);
const executable = computed(() => !!(mode.value & executeMask));
const dates = computed(() => entry.value && [
  {
    label: t('created'),
    time: entry.value.createdTime,
  },
  {
    label: t('fileBrowser.modified'),
    time: entry.value.modifiedTime,
  },
  {
    label: t('accessed'),
    time: entry.value.accessedTime,
  },
]);
const sizes = computed(() => [
  {
    label: t('size'),
    bytes: summary.value.size,
  },
  {
    label: t('fileBrowser.propertyDetails.onDisk'),
    bytes: summary.value.allocatedSize,
  },
].map(({ label, bytes }) => ({
  label,
  value: bytes === null ? null : formatPropertySize(bytes, locale.value),
})));

onScopeDispose(() => {
  disposed = true;
});

onMounted(async () => {
  try {
    const results = await getPropertiesMetadata(props.paths);

    if (disposed) {
      return;
    }

    entries.value = results.flatMap(result => 'Ok' in result ? [result.Ok] : []);
    loadErrors.value = results.flatMap(result => 'Err' in result ? [result.Err] : []);
    name.value = entry.value?.name ?? '';
    void folders.start(entries.value.filter(item => item.isDir).map(item => item.path));
  }
  catch (error) {
    loadErrors.value = [String(error)];
  }
  finally {
    loading.value = false;
  }
});

watch([tab, entry, applying], async ([selectedTab, item, saving]) => {
  if (selectedTab !== 'permissions' || !item || saving || properties.value || permissionsError.value || permissionsLoading.value) {
    return;
  }

  permissionsLoading.value = true;

  try {
    const details = await getFileProperties(item.path);
    properties.value = details;
    mode.value = details.mode;
  }
  catch (error) {
    permissionsError.value = String(error);
  }
  finally {
    permissionsLoading.value = false;
  }
});

function formatDate(timestamp: number) {
  return formatRelativeDateDisplay({
    timestamp,
    referenceNowMs,
    dateTimeOptions: settings.userSettings.dateTime,
    appLocale: locale.value,
    translate: t,
  });
}

function absoluteDate(timestamp: number) {
  return formatAbsoluteDateDisplay(timestamp, settings.userSettings.dateTime, locale.value);
}

function setBits(mask: number, checked: boolean | 'indeterminate') {
  mode.value = changeMode(mode.value, mask, checked === true);
}

async function copyLocation() {
  if (!summary.value.location) {
    return;
  }

  try {
    await navigator.clipboard.writeText(summary.value.location);
    copyState.value = t('notifications.copied');
  }
  catch (error) {
    applyError.value = String(error);
  }
}

function updateOpen(value: boolean) {
  if (!value && !applying.value) {
    open.value = false;
  }
}

function restoreFocus(event: Event) {
  if (previousFocus instanceof HTMLElement && previousFocus.isConnected) {
    event.preventDefault();
    previousFocus.focus({ preventScroll: true });
  }

  emit('close', props.id);
}

function applyOnEnter(event: KeyboardEvent) {
  const target = event.target as HTMLElement;

  if (event.isComposing || event.altKey || target.closest('button:not([role="checkbox"], [role="switch"])')) {
    return;
  }

  event.preventDefault();
  event.stopPropagation();
  void apply();
}

function assertSameFile(previous: FileProperties, current: FileProperties) {
  if (previous.identity.device !== current.identity.device || previous.identity.inode !== current.identity.inode) {
    throw FILE_PROPERTIES_CHANGED;
  }
}

async function apply() {
  const item = entry.value;

  if (!item || applying.value || permissionsLoading.value || invalidName.value || (!renameChanged.value && !modeChanged.value)) {
    return;
  }

  applying.value = true;
  applyError.value = '';
  let path = item.path;
  const before = modeChanged.value ? properties.value : undefined;
  const wanted = mode.value;

  try {
    if (renameChanged.value) {
      if (before) {
        assertSameFile(before, await getFileProperties(path));
      }

      await folders.stop();
      const renamedPath = await renameItem(item, name.value);

      if (!renamedPath) {
        return;
      }

      path = renamedPath;
      folders.remap(item.path, path);
      const [result] = await getPropertiesMetadata([path]).catch(() => []);
      entries.value = [result && 'Ok' in result
        ? result.Ok
        : {
            ...item,
            path,
            name: name.value.trim(),
          }];
      name.value = entries.value[0]!.name;
    }

    if (before) {
      const edit = {
        identity: before.identity,
        changed: before.mode ^ wanted,
      };

      if (item.isFile && canApplyExecutableOnly(before.mode, wanted)) {
        await setFileExecutable(path, wanted & executeMask, edit);
      }
      else {
        await setFilePermissions(path, wanted, undefined, edit);
      }

      const updated = await getFileProperties(path);
      assertSameFile(before, updated);
      properties.value = updated;
      mode.value = updated.mode;
    }
  }
  catch (error) {
    applyError.value = error === FILE_PROPERTIES_CHANGED
      ? t('fileBrowser.propertyDetails.changedReload')
      : t('fileBrowser.propertyDetails.permissionsFailed', { error: String(error) });
  }
  finally {
    applying.value = false;
  }
}
</script>

<template>
  <Dialog
    :open="open"
    @update:open="updateOpen"
  >
    <DialogContent
      class="file-properties"
      @close-auto-focus="restoreFocus"
    >
      <form
        class="file-properties__form"
        @submit.prevent="apply"
        @keydown.enter.capture="applyOnEnter"
      >
        <DialogTitle>{{ t('fileBrowser.actions.properties') }}</DialogTitle>
        <DialogDescription class="sr-only">
          {{ t('settingsTabs.general') }}, {{ t('fileBrowser.propertyDetails.permissions') }}
        </DialogDescription>

        <div class="file-properties__identity">
          <FileBrowserEntryIcon
            v-if="iconEntry"
            :entry="iconEntry"
            :size="48"
            aria-hidden="true"
          />
          <FilesIcon
            v-else
            :size="48"
            :stroke-width="1.7"
            absolute-stroke-width
            aria-hidden="true"
          />
          <Input
            v-if="entry"
            v-model="name"
            :aria-label="t('name')"
            :aria-invalid="invalidName"
            :aria-describedby="invalidName ? 'properties-invalid-name' : undefined"
            :readonly="!canRename"
            :disabled="applying"
          />
          <span v-else-if="count > 1">{{ t('fileBrowser.selectedItems', { count }) }}</span>
          <span
            v-else
            class="file-properties__path"
          >{{ paths[0] }}</span>
        </div>
        <p
          v-if="invalidName"
          id="properties-invalid-name"
          class="file-properties__error"
        >
          {{ t('fileDialog.invalidFileName', { name }) }}
        </p>

        <Tabs v-model="tab">
          <TabsList :aria-label="t('fileBrowser.actions.properties')">
            <TabsTrigger value="general">
              {{ t('settingsTabs.general') }}
            </TabsTrigger>
            <TabsTrigger value="permissions">
              {{ t('fileBrowser.propertyDetails.permissions') }}
            </TabsTrigger>
          </TabsList>

          <TabsContent
            value="general"
            class="file-properties__panel"
          >
            <dl class="file-properties__details">
              <template v-if="iconEntry">
                <dt>{{ t('type') }}</dt>
                <dd>{{ getDirEntryKindLabel(iconEntry, t) }}</dd>
              </template>

              <dt>{{ t('fileBrowser.propertyDetails.location') }}</dt>
              <dd class="file-properties__location">
                <span class="file-properties__path">{{ summary.location ?? t('fileBrowser.propertyDetails.variousLocations') }}</span>
                <Button
                  v-if="summary.location"
                  type="button"
                  size="xs"
                  variant="ghost"
                  :aria-label="t('settings.addressBar.copyPathToClipboard')"
                  :title="copyState || t('settings.addressBar.copyPathToClipboard')"
                  @click="copyLocation"
                >
                  <CopyIcon
                    :size="14"
                    aria-hidden="true"
                  />
                </Button>
                <span
                  class="sr-only"
                  role="status"
                >{{ copyState }}</span>
              </dd>

              <template
                v-for="{ label, value } in sizes"
                :key="label"
              >
                <dt>{{ label }}</dt>
                <dd>
                  {{ value?.display ?? '-' }}
                  <span
                    v-if="value?.exactBytes"
                    class="file-properties__bytes"
                  >
                    {{ t('fileBrowser.propertyDetails.exactBytes', { count: value.exactBytes }) }}
                  </span>
                </dd>
              </template>

              <template v-if="entry?.isDir && summary.size !== null">
                <dt>{{ t('fileBrowser.propertyDetails.contains') }}</dt>
                <dd>
                  {{ t('fileBrowser.propertyDetails.contents', {
                    files: t('fileBrowser.fileCount', summary.fileCount),
                    folders: t('fileBrowser.directoryCount', summary.dirCount),
                  }) }}
                </dd>
              </template>

              <template
                v-for="{ label, time } in dates"
                :key="label"
              >
                <dt>{{ label }}</dt>
                <dd
                  class="file-properties__number"
                  :title="absoluteDate(time)"
                >
                  {{ formatDate(time) }}
                </dd>
              </template>

              <template v-if="entry?.linkTarget != null">
                <dt>{{ t('fileBrowser.linkTarget') }}</dt>
                <dd class="file-properties__path">
                  {{ entry.linkTarget }}
                </dd>
              </template>

              <template v-if="drive">
                <dt>{{ t('fileBrowser.propertyDetails.drive') }}</dt>
                <dd class="file-properties__path">
                  {{ drive.name }}<template v-if="drive.file_system">
                    ({{ drive.file_system }})
                  </template>
                </dd>
              </template>
            </dl>

            <div
              v-if="loading || scanning"
              class="file-properties__scan"
            >
              <LoaderCircleIcon
                :size="14"
                class="file-properties__spinner"
                aria-hidden="true"
              />
              <span role="status">{{ loading ? t('loading') : t('fileBrowser.sizeTooltip.loading') }}</span>
              <Button
                v-if="scanning"
                type="button"
                variant="secondary"
                size="xs"
                @click="folders.stop"
              >
                {{ t('cancel') }}
              </Button>
            </div>
            <p
              v-else-if="cancelled"
              class="file-properties__muted"
              role="status"
            >
              {{ t('fileBrowser.propertyDetails.scanCancelled') }}
            </p>
            <p
              v-else-if="incomplete || (entries.length > 0 && loadErrors.length)"
              class="file-properties__muted"
              role="status"
            >
              {{ t('fileBrowser.propertyDetails.partialSize') }}
            </p>
            <p
              v-if="loadErrors.length"
              class="file-properties__error"
              role="alert"
            >
              {{ loadErrors[0] }}
            </p>
          </TabsContent>

          <TabsContent
            value="permissions"
            class="file-properties__panel"
          >
            <p
              v-if="count > 1"
              class="file-properties__muted"
            >
              {{ t('fileBrowser.propertyDetails.selectOne') }}
            </p>
            <p
              v-else-if="permissionsError || loadErrors.length"
              class="file-properties__error"
              role="alert"
            >
              {{ permissionsError || loadErrors[0] }}
            </p>
            <p
              v-else-if="!properties"
              role="status"
            >
              {{ t('loading') }}
            </p>
            <template v-else>
              <dl class="file-properties__details">
                <dt>{{ t('fileBrowser.propertyDetails.owner') }}</dt>
                <dd>
                  {{ properties.owner ?? properties.uid }}<span
                    v-if="properties.owner"
                    class="file-properties__bytes"
                  > ({{ properties.uid }})</span>
                </dd>
                <dt>{{ t('fileBrowser.propertyDetails.group') }}</dt>
                <dd>
                  {{ properties.group ?? properties.gid }}<span
                    v-if="properties.group"
                    class="file-properties__bytes"
                  > ({{ properties.gid }})</span>
                </dd>
              </dl>

              <table class="file-properties__permissions">
                <thead>
                  <tr>
                    <td />
                    <th
                      v-for="{ key } in permissionBits"
                      :key="key"
                      scope="col"
                    >
                      {{ t(`fileBrowser.propertyDetails.${key}`) }}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="{ key, shift } in permissionClasses"
                    :key="key"
                  >
                    <th scope="row">
                      {{ t(`fileBrowser.propertyDetails.${key}`) }}
                    </th>
                    <td
                      v-for="{ key: bitKey, bit } in permissionBits"
                      :key="bit"
                    >
                      <Checkbox
                        :model-value="!!(mode & (bit << shift))"
                        :disabled="!canChangeMode || applying"
                        :aria-label="`${t(`fileBrowser.propertyDetails.${key}`)}: ${t(`fileBrowser.propertyDetails.${bitKey}`)}`"
                        @update:model-value="setBits(bit << shift, $event)"
                      />
                    </td>
                  </tr>
                </tbody>
              </table>

              <div class="file-properties__mode-row">
                <div class="file-properties__mode">
                  <span class="file-properties__octal">{{ formatOctalMode(mode) }}</span>
                  <span class="file-properties__label">{{ t('fileBrowser.propertyDetails.mode') }}</span>
                </div>
                <label
                  v-if="entry?.isFile"
                  class="file-properties__execute"
                >
                  {{ t('fileBrowser.propertyDetails.runAsProgram') }}
                  <Switch
                    :model-value="executable"
                    :disabled="!canChangeMode || applying"
                    @update:model-value="setBits(executeMask, $event)"
                  />
                </label>
              </div>

              <p
                v-if="!canChangeMode"
                class="file-properties__muted"
                role="status"
              >
                {{ t(entry?.linkTarget === null ? 'fileBrowser.propertyDetails.notOwner' : 'fileBrowser.propertyDetails.linkPermissions') }}
              </p>
            </template>
          </TabsContent>
        </Tabs>

        <p
          v-if="applyError"
          class="file-properties__error"
          role="alert"
        >
          {{ applyError }}
        </p>

        <DialogFooter>
          <Button
            type="button"
            variant="secondary"
            :disabled="applying"
            @click="updateOpen(false)"
          >
            {{ t(renameChanged || modeChanged ? 'cancel' : 'close') }}
          </Button>
          <Button
            v-if="count === 1"
            type="submit"
            :disabled="permissionsLoading || invalidName || (!renameChanged && !modeChanged)"
            :is-loading="applying"
          >
            {{ t('fileBrowser.propertyDetails.apply') }}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
:global(.file-properties.sigma-ui-dialog-content) {
  width: min(29rem, calc(100vw - var(--vela-space-7)));
  max-height: calc(100vh - var(--vela-space-7));
  padding: var(--vela-space-6);
  overflow-y: auto;
}

.file-properties__form,
.file-properties__panel {
  display: grid;
  min-width: 0;
  gap: var(--vela-space-5);
}

.file-properties__panel {
  margin-block-start: var(--vela-space-5);
}

.file-properties__identity {
  display: flex;
  align-items: center;
  gap: var(--vela-space-5);
}

.file-properties__identity > :first-child {
  flex-shrink: 0;
}

.file-properties__details {
  display: grid;
  align-items: baseline;
  margin: 0;
  gap: var(--vela-space-4) var(--vela-space-5);
  grid-template-columns: minmax(6rem, max-content) minmax(0, 1fr);
}

.file-properties__details dd {
  min-width: 0;
  margin: 0;
}

.file-properties__details dt,
.file-properties__label,
.file-properties__permissions thead th {
  color: var(--vela-grey);
  font: var(--vela-label)/1.4 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

.file-properties__location,
.file-properties__scan,
.file-properties__execute,
.file-properties__mode,
.file-properties__mode-row {
  display: flex;
  align-items: center;
  gap: var(--vela-space-4);
}

.file-properties__path {
  min-width: 0;
  overflow-wrap: anywhere;
  user-select: text;
}

.file-properties__bytes,
.file-properties__number {
  font: var(--vela-text-num)/1.4 var(--vela-font-mono);
}

.file-properties__bytes,
.file-properties__muted,
.file-properties__scan {
  color: var(--vela-grey);
}

.file-properties__bytes {
  margin-inline-start: var(--vela-space-2);
}

.file-properties__scan button {
  margin-inline-start: auto;
}

.file-properties__spinner {
  animation: properties-spin 1s linear infinite;
}

.file-properties__mode-row {
  flex-wrap: wrap;
  justify-content: space-between;
}

.file-properties__permissions {
  width: 100%;
  padding: var(--vela-space-2) var(--vela-space-4);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-menu);
  border-collapse: separate;
  border-spacing: 0;
}

.file-properties__permissions th,
.file-properties__permissions td {
  padding: var(--vela-space-2);
  font-weight: 400;
  text-align: start;
}

.file-properties__permissions thead th {
  text-align: center;
}

.file-properties__permissions td :deep(.sigma-ui-checkbox) {
  border-color: var(--vela-line);
  border-radius: var(--vela-r-pill);
  margin-inline: auto;
}

.file-properties__permissions td :deep(.sigma-ui-checkbox[data-state='checked']) {
  border-color: var(--vela-fg);
}

.file-properties__octal {
  font: 900 max(26px, calc(26px * var(--vela-text-scale)))/1 var(--vela-font-dot);
  font-variation-settings: 'ROND' 100, 'wght' 900;
}

.file-properties__error {
  color: var(--vela-red);
  overflow-wrap: anywhere;
}

@keyframes properties-spin {
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .file-properties__spinner {
    animation: none;
  }
}
</style>
