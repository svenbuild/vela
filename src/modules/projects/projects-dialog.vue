<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import {
  computed, nextTick, onBeforeUnmount, ref, watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { FolderOpenIcon, PencilIcon, RefreshCwIcon, Trash2Icon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { useProjectsStore, type Project } from '@/stores/storage/projects';

type Editor = { action: 'create' } | {
  action: 'rename' | 'update' | 'remove';
  project: Project;
};

const open = defineModel<boolean>('open', { required: true });
const { t } = useI18n();
const router = useRouter();
const store = useProjectsStore();
const editor = ref<Editor | null>(null);
const draft = ref('');
const saving = ref(false);
const switching = ref(false);
const busy = computed(() => saving.value || switching.value);
let switchRequest = 0;
const loaded = ref(false);
const message = ref('');
const nameInput = ref<InstanceType<typeof Input>>();
const cancelButton = ref<InstanceType<typeof Button>>();
const createButton = ref<InstanceType<typeof Button>>();
const projectActions = [
  {
    action: 'rename',
    label: 'projectViews.rename',
    icon: PencilIcon,
  },
  {
    action: 'update',
    label: 'projectViews.update',
    icon: RefreshCwIcon,
  },
  {
    action: 'remove',
    label: 'projectViews.remove',
    icon: Trash2Icon,
  },
] as const;

const editingName = computed(() => editor.value?.action === 'create' || editor.value?.action === 'rename');
const duplicate = computed(() => {
  const editing = editor.value;
  const ignoredId = editing?.action === 'rename' ? editing.project.id : undefined;
  return store.getProjectNameError(draft.value, ignoredId) === 'taken';
});

async function run(operation: () => Promise<unknown>) {
  if (busy.value) {
    return false;
  }

  saving.value = true;
  message.value = '';

  try {
    if (await operation()) return true;
  }
  catch {
    // A storage error and a refused write both leave the editor available for retry.
  }
  finally {
    saving.value = false;
  }

  message.value = t(loaded.value ? 'projectViews.failed' : 'projectViews.loadFailed');
  return false;
}

function loadProjects() {
  return run(async () => {
    loaded.value = await store.init();
    return loaded.value;
  });
}

watch(open, (value) => {
  if (value) {
    editor.value = null;
    loaded.value = false;
    void loadProjects();
  }
  else {
    cancelSwitch();
  }
}, { immediate: true });

onBeforeUnmount(cancelSwitch);

async function startEdit(next: Editor) {
  message.value = '';
  editor.value = next;
  draft.value = next.action === 'rename' ? next.project.name : '';
  await nextTick();

  if (editingName.value) {
    const input = nameInput.value?.$el as HTMLInputElement | undefined;
    input?.focus();
    input?.select();
  }
  else {
    cancelButton.value?.$el.focus();
  }
}

async function finishEdit() {
  const editing = editor.value;
  message.value = '';
  editor.value = null;
  await nextTick();
  // The row buttons are rendered again after the editor closes.
  const button = editing && editing.action !== 'create'
    ? document.getElementById(actionId(editing.project.id, editing.action))
    : null;
  (button ?? createButton.value?.$el)?.focus();
}

function actionId(id: string, action: string) {
  return `project-${action}-${id}`;
}

function handleEscape(event: KeyboardEvent) {
  if (editor.value || saving.value) {
    event.preventDefault();

    if (!busy.value) {
      void finishEdit();
    }
  }
}

async function submitEdit() {
  const editing = editor.value;
  const name = draft.value.trim();

  if (!editing || (editingName.value && (!name || duplicate.value))) {
    return;
  }

  const saved = await run(async () => {
    switch (editing.action) {
      case 'create':
        return store.createProject(name);
      case 'rename':
        return store.renameProject(editing.project.id, name);
      case 'update':
        return store.updateProject(editing.project.id);
      case 'remove':
        return store.deleteProject(editing.project.id);
    }
  });

  if (saved) {
    await finishEdit();
  }
}

function cancelSwitch() {
  if (switching.value) {
    switchRequest++;
    store.cancelOpen();
    switching.value = false;
  }
}

async function switchView(project?: Project) {
  if (busy.value) return;
  const request = ++switchRequest;
  switching.value = true;
  message.value = '';

  try {
    const result = project
      ? await store.openProject(project.id)
      : await store.restorePreviousView();

    if (request !== switchRequest || result.status === 'superseded') return;

    const skipped = result.skippedPaths.length ? t('projectViews.missing', result.skippedPaths.length) : '';

    if (result.status === 'unavailable') {
      message.value = [t('projectViews.viewUnavailable'), skipped].filter(Boolean).join(' ');
    }
    else if (result.status === 'notFound') {
      message.value = t('projectViews.failed');
    }
    else {
      if (router.currentRoute.value.name !== 'navigator') {
        await router.push({ name: 'navigator' });
      }

      if (request !== switchRequest) return;

      if (skipped) {
        message.value = skipped;
      }
      else {
        open.value = false;
      }
    }
  }
  catch {
    if (request === switchRequest) message.value = t('projectViews.failed');
  }
  finally {
    if (request === switchRequest) switching.value = false;
  }
}
</script>

<template>
  <Dialog
    :open="open"
    @update:open="value => { if (!saving) open = value }"
  >
    <DialogContent
      class="projects-dialog"
      @escape-key-down="handleEscape"
    >
      <DialogHeader>
        <DialogTitle>{{ t('projectViews.title') }}</DialogTitle>
        <DialogDescription>{{ t('projectViews.description') }}</DialogDescription>
      </DialogHeader>

      <form
        v-if="editor"
        class="projects-dialog__editor"
        @submit.prevent="submitEdit"
      >
        <template v-if="editingName">
          <label for="project-name">{{ t('projectViews.name') }}</label>
          <Input
            id="project-name"
            ref="nameInput"
            v-model="draft"
            :disabled="busy"
            :aria-invalid="duplicate"
            :aria-describedby="duplicate ? 'project-name-error' : undefined"
          />
          <p
            v-if="duplicate"
            id="project-name-error"
            role="alert"
          >
            {{ t('projectViews.duplicate') }}
          </p>
        </template>
        <p v-else-if="editor.action === 'update' || editor.action === 'remove'">
          {{ t(editor.action === 'update' ? 'projectViews.confirmUpdate' : 'projectViews.confirmRemove', { name: editor.project.name }) }}
        </p>
        <div class="projects-dialog__actions">
          <Button
            ref="cancelButton"
            type="button"
            variant="ghost"
            :disabled="busy"
            @click="finishEdit"
          >
            {{ t('projectViews.cancel') }}
          </Button>
          <Button
            type="submit"
            :variant="editor.action === 'remove' ? 'destructive' : 'default'"
            :disabled="busy || (editingName && (!draft.trim() || duplicate))"
          >
            {{ editingName ? t('projectViews.save') : editor.action === 'update' ? t('projectViews.replaceAction') : t('projectViews.removeAction') }}
          </Button>
        </div>
      </form>

      <template v-else-if="loaded">
        <ul
          v-if="store.projects.length"
          class="projects-dialog__list"
        >
          <li
            v-for="project in store.projects"
            :key="project.id"
            class="projects-dialog__row"
          >
            <Button
              variant="ghost"
              class="projects-dialog__project"
              :disabled="busy"
              :title="t('projectViews.open', { name: project.name })"
              :aria-label="t('projectViews.open', { name: project.name })"
              @click="switchView(project)"
            >
              <FolderOpenIcon :size="16" />
              <span>{{ project.name }}</span>
            </Button>
            <Button
              v-for="{ action, label, icon } in projectActions"
              :id="actionId(project.id, action)"
              :key="action"
              variant="ghost"
              size="icon"
              :disabled="busy"
              :title="t(label, { name: project.name })"
              :aria-label="t(label, { name: project.name })"
              @click="startEdit({ action, project })"
            >
              <component
                :is="icon"
                :size="15"
              />
            </Button>
          </li>
        </ul>
        <p v-else>
          {{ t('projectViews.empty') }}
        </p>
        <div class="projects-dialog__actions">
          <Button
            v-if="store.hasPreviousView"
            variant="ghost"
            :disabled="busy"
            @click="switchView()"
          >
            {{ t('projectViews.restore') }}
          </Button>
          <Button
            ref="createButton"
            :disabled="busy"
            @click="startEdit({ action: 'create' })"
          >
            {{ t('projectViews.saveCurrent') }}
          </Button>
        </div>
      </template>
      <Button
        v-else-if="!busy"
        variant="secondary"
        @click="loadProjects"
      >
        {{ t('projectViews.retry') }}
      </Button>
      <p
        v-if="busy || message"
        role="status"
      >
        {{ busy ? t('projectViews.working') : message }}
      </p>
    </DialogContent>
  </Dialog>
</template>

<style>
.projects-dialog {
  width: min(32rem, calc(100vw - 2rem));
  max-height: calc(100dvh - 2rem);
  overflow-y: auto;
}

.projects-dialog__editor,
.projects-dialog__list {
  display: grid;
  gap: var(--vela-space-3);
}

.projects-dialog__list {
  max-height: 44vh;
  padding: var(--vela-border);
  list-style: none;
  overflow-y: auto;
}

.projects-dialog__row,
.projects-dialog__actions {
  display: flex;
  align-items: center;
  gap: var(--vela-space-2);
}

.projects-dialog__actions {
  flex-wrap: wrap;
  justify-content: flex-end;
}

.projects-dialog__project {
  min-width: 0;
  flex: 1;
  justify-content: flex-start;
  font: inherit;
  letter-spacing: normal;
  text-transform: none;
}

.projects-dialog__project span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
