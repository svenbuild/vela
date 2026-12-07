<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

<script setup lang="ts">
import {
  computed, markRaw, onMounted, ref, shallowRef,
} from 'vue';
import { FileIcon, LoaderCircleIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { toast, ToastStatic } from '@/components/ui/toaster';
import type { DirEntry } from '@/types/dir-entry';
import {
  clearAssociatedProgramsCache,
  getAssociatedPrograms,
  getAssociationKey,
  haveOneExtension,
  getInstalledApps,
  openWithProgram,
  type AssociatedProgram,
} from '@/utils/associated-programs';
import { setDefaultAppForMime } from '@/utils/set-default-app-for-mime';

/** Error code of the backend when mimeapps.list is a link of another tool. */
const MIMEAPPS_SYMLINK_ERROR = 'mimeapps-list-is-symlink';

const props = defineProps<{
  id: number;
  entries: DirEntry[];
}>();
const emit = defineEmits<{ close: [id: number] }>();

const { t } = useI18n();

const open = ref(true);
const loading = ref(true);
const busy = ref(false);
const error = ref('');
const query = ref('');
const always = ref(false);
const selectedId = ref<string>();
const fileType = ref<string | null>(null);
const suggestedApps = shallowRef<AssociatedProgram[]>([]);
const otherApps = shallowRef<AssociatedProgram[]>([]);

// One default app can only be saved when all selected files are of one type.
const canAlwaysUse = computed(() => !!fileType.value && haveOneExtension(props.entries));

const fileName = computed(() => props.entries.length === 1
  ? props.entries[0].name
  : t('openWith.itemCount', { count: props.entries.length }));

function matches(app: AssociatedProgram) {
  return app.name.toLowerCase().includes(query.value.trim().toLowerCase());
}

const sections = computed(() => [
  {
    label: t('openWith.suggestedApps'),
    apps: suggestedApps.value.filter(matches),
  },
  {
    label: t('openWith.otherApps'),
    apps: otherApps.value.filter(matches),
  },
].filter(section => section.apps.length > 0));

/** The selected app, only while the search shows it. */
const chosenId = computed(() => sections.value
  .flatMap(section => section.apps)
  .find(app => app.path === selectedId.value)?.path);

onMounted(async () => {
  try {
    const [associated, installed] = await Promise.all([
      getAssociatedPrograms(props.entries[0]),
      getInstalledApps(),
    ]);
    const suggested = [
      associated.default_program,
      ...associated.recommended_programs,
      ...associated.other_programs,
    ].filter((app): app is AssociatedProgram => !!app);
    const suggestedIds = new Set(suggested.map(app => app.path));

    fileType.value = associated.file_type;
    suggestedApps.value = suggested;
    otherApps.value = installed.filter(app => !suggestedIds.has(app.path));
    selectedId.value = suggested[0]?.path ?? installed[0]?.path;
  }
  catch (loadError) {
    error.value = String(loadError);
  }
  finally {
    loading.value = false;
  }
});

async function openSelected() {
  const appId = chosenId.value;

  if (!appId || busy.value) return;

  busy.value = true;
  error.value = '';

  if (always.value && canAlwaysUse.value) {
    await saveDefaultApp(appId);
  }

  try {
    await openWithProgram(props.entries.map(entry => entry.path), appId);
    open.value = false;
  }
  catch (openError) {
    const detail = openError instanceof Error ? openError.message : String(openError);
    error.value = `${t('openWith.failedToOpenFile')}: ${detail}`;
  }
  finally {
    busy.value = false;
  }
}

/** A failed save is shown, the file still opens. */
async function saveDefaultApp(appId: string) {
  try {
    // Read the type again: the list may come from the cache of another file.
    await setDefaultAppForMime(appId, await getAssociationKey(props.entries[0].path));
  }
  catch (saveError) {
    const detail = saveError instanceof Error ? saveError.message : String(saveError);
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('openWith.failedToSetDefault'),
          description: detail === MIMEAPPS_SYMLINK_ERROR ? t('openWith.mimeappsSymlink') : detail,
        },
      },
    });
  }
  finally {
    clearAssociatedProgramsCache();
  }
}

function updateOpen(value: boolean) {
  if (!value && !busy.value) {
    open.value = false;
  }
}
</script>

<template>
  <Dialog
    :open="open"
    @update:open="updateOpen"
  >
    <DialogContent
      class="choose-app"
      @close-auto-focus="emit('close', props.id)"
    >
      <form
        class="choose-app__form"
        @submit.prevent="openSelected"
      >
        <DialogTitle>{{ t('openWith.chooseAppTitle') }}</DialogTitle>
        <DialogDescription class="choose-app__file">
          {{ fileName }}
        </DialogDescription>

        <Input
          v-model="query"
          :placeholder="t('openWith.searchApps')"
          :aria-label="t('openWith.searchApps')"
        />

        <div
          v-if="loading"
          class="choose-app__status"
        >
          <LoaderCircleIcon
            :size="16"
            class="choose-app__spinner"
          />
          {{ t('openWith.loadingPrograms') }}
        </div>

        <div
          v-else
          class="choose-app__list"
          role="listbox"
          :aria-label="t('openWith.chooseAppTitle')"
        >
          <template
            v-for="section in sections"
            :key="section.label"
          >
            <div class="choose-app__label">
              {{ section.label }}
            </div>
            <button
              v-for="app in section.apps"
              :key="app.path"
              type="button"
              role="option"
              class="choose-app__app"
              :aria-selected="app.path === selectedId"
              @click="selectedId = app.path"
              @dblclick="openSelected"
            >
              <img
                v-if="app.icon"
                :src="app.icon"
                class="choose-app__icon"
                alt=""
              >
              <FileIcon
                v-else
                :size="20"
                class="choose-app__icon"
              />
              <span class="choose-app__name">{{ app.name }}</span>
              <span
                v-if="app.is_default"
                class="choose-app__default"
              >{{ t('openWith.defaultApp') }}</span>
            </button>
          </template>
          <div
            v-if="!sections.length"
            class="choose-app__status"
          >
            {{ t('openWith.noProgramsFound') }}
          </div>
        </div>

        <label
          v-if="canAlwaysUse"
          class="choose-app__always"
        >
          <Checkbox
            v-model="always"
            :disabled="busy"
          />
          {{ t('openWith.alwaysUseForType', { type: fileType }) }}
        </label>

        <p
          v-if="error"
          class="choose-app__error"
          role="alert"
        >
          {{ error }}
        </p>

        <DialogFooter>
          <Button
            type="button"
            variant="ghost"
            :disabled="busy"
            @click="updateOpen(false)"
          >
            {{ t('cancel') }}
          </Button>
          <Button
            type="submit"
            :disabled="!chosenId || loading"
            :is-loading="busy"
          >
            {{ t('openWith.open') }}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
:global(.choose-app.vela-ui-dialog-content) {
  width: min(26rem, calc(100vw - var(--vela-space-7)));
  max-height: calc(100vh - var(--vela-space-7));
  padding: var(--vela-space-6);
}

.choose-app__form {
  display: grid;
  min-width: 0;
  gap: var(--vela-space-5);
}

.choose-app__file {
  overflow: hidden;
  color: var(--vela-grey);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.choose-app__list {
  display: grid;
  max-height: min(22rem, 50vh);
  align-content: start;
  overflow-y: auto;
}

.choose-app__label {
  padding: var(--vela-space-4) var(--vela-space-2) var(--vela-space-2);
  color: var(--vela-grey);
  font: var(--vela-label)/1.4 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

.choose-app__label:first-child {
  padding-top: 0;
}

.choose-app__app {
  display: flex;
  min-width: 0;
  min-height: var(--vela-row);
  align-items: center;
  padding: var(--vela-space-2);
  border: 0;
  border-radius: var(--vela-r-pill);
  background: transparent;
  color: var(--vela-fg);
  cursor: default;
  font: inherit;
  gap: var(--vela-space-4);
  text-align: start;
}

.choose-app__app:hover {
  background: var(--vela-hover);
}

.choose-app__app[aria-selected='true'] {
  background: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.choose-app__icon {
  width: 20px;
  height: 20px;
  flex-shrink: 0;
  object-fit: contain;
}

.choose-app__name {
  overflow: hidden;
  flex: 1;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.choose-app__default {
  font: var(--vela-label)/1.4 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  opacity: 0.7;
  text-transform: uppercase;
}

.choose-app__always,
.choose-app__status {
  display: flex;
  align-items: center;
  gap: var(--vela-space-4);
}

.choose-app__status {
  padding: var(--vela-space-2);
  color: var(--vela-grey);
}

.choose-app__error {
  margin: 0;
  color: var(--vela-red);
  overflow-wrap: anywhere;
}

.choose-app__spinner {
  animation: choose-app-spin 1s linear infinite;
}

@keyframes choose-app-spin {
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .choose-app__spinner {
    animation: none;
  }
}
</style>
