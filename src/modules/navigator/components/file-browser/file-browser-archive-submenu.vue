<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, inject, markRaw, ref, watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { toast, ToastStatic } from '@/components/ui/toaster';
import type { DirEntry } from '@/types/dir-entry';
import type { ConflictItem } from '@/stores/runtime/clipboard';
import { ContextMenuSub } from 'reka-ui';
import {
  ContextMenuItem,
  ContextMenuSubTrigger,
  ContextMenuSubContent,
} from '@/components/ui/context-menu';
import { FileArchiveIcon, PackageOpenIcon } from '@lucide/vue';
import { FILE_BROWSER_CONTEXT_KEY } from './composables/use-file-browser-context';
import { useArchiveJobsStore } from '@/stores/runtime/archive-jobs';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { translateArchiveErrorMessage } from '@/utils/translate-archive-error-message';
import normalizePath, { canonicalizePath, getParentPath, getPathDisplayName, joinPath } from '@/utils/normalize-path';
import uniqueId from '@/utils/unique-id';
import { CREATABLE_ARCHIVE_EXTENSIONS, isArchiveEntryPath, isArchiveFileName } from '@/utils/archive-browse';

const props = defineProps<{
  selectedEntries: DirEntry[];
}>();

const { t } = useI18n();

const fileBrowserContext = inject(FILE_BROWSER_CONTEXT_KEY, undefined)?.value;

const archiveJobsStore = useArchiveJobsStore();
const dirSizesStore = useDirSizesStore();
const workspacesStore = useWorkspacesStore();

function parentDirectoryOfEntry(entry: DirEntry): string {
  const path = entry.path;
  const lastSeparator = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));

  if (lastSeparator > 0) {
    return path.substring(0, lastSeparator);
  }

  if (lastSeparator === 0) {
    return path.substring(0, 1);
  }

  return path;
}

const compressDestinationParentDirectory = computed(() => {
  if (fileBrowserContext) {
    return fileBrowserContext.currentPath.value;
  }

  const firstEntry = props.selectedEntries[0];

  if (!firstEntry) {
    return undefined;
  }

  return parentDirectoryOfEntry(firstEntry);
});

const extractHereDestination = computed(() => {
  if (fileBrowserContext) {
    return fileBrowserContext.currentPath.value;
  }

  const firstEntry = props.selectedEntries[0];

  if (!firstEntry) {
    return null;
  }

  return parentDirectoryOfEntry(firstEntry);
});

const singleFilePath = computed(() => {
  const [entry] = props.selectedEntries;

  return props.selectedEntries.length === 1 && !entry.is_dir ? entry.path : null;
});

// The backend detects archives by their content, so renamed archives work too.
// `undefined` while it checks, `null` when the file is not an archive.
const extractFolderName = ref<string | null | undefined>(undefined);

watch(singleFilePath, async (path) => {
  extractFolderName.value = path === null ? null : undefined;

  if (path === null) {
    return;
  }

  const folderName = await invoke<string | null>('extract_folder_name', { path }).catch(() => null);

  if (singleFilePath.value === path) {
    extractFolderName.value = folderName;
  }
}, { immediate: true });

const archiveEntry = computed(() => (extractFolderName.value ? props.selectedEntries[0] : null));

const showExtractSubmenu = computed(() => archiveEntry.value !== null);

// Files that are zips inside (.docx, .jar, .apk) can still be compressed; only a name that
// says archive hides it. Entries inside an archive are not files on disk, so they cannot.
const showCompressSubmenu = computed(() => {
  const [entry] = props.selectedEntries;

  if (props.selectedEntries.some(selectedEntry => isArchiveEntryPath(selectedEntry.path))) {
    return false;
  }

  if (props.selectedEntries.length !== 1 || entry.is_dir) {
    return props.selectedEntries.length > 0;
  }

  return !isArchiveFileName(entry.name);
});

const archiveStemForExtractLabel = computed(() => extractFolderName.value ?? '');

const quickCompressZipFileName = computed(() => {
  if (props.selectedEntries.length === 1) {
    return `${props.selectedEntries[0].name}.zip`;
  }

  return t('fileBrowser.archive.multiSelectionArchiveFileName');
});

const defaultSaveArchivePath = computed(() => {
  const parentPath = compressDestinationParentDirectory.value;

  if (!parentPath) {
    return undefined;
  }

  const separator = parentPath.includes('\\') ? '\\' : '/';
  return `${parentPath}${separator}${quickCompressZipFileName.value}`;
});

function afterArchiveComplete(detail?: { resultPath?: string | null }) {
  if (fileBrowserContext && detail?.resultPath) {
    const entryPath = normalizePath(detail.resultPath);
    const parentPath = getParentPath(entryPath);

    if (parentPath !== null && normalizePath(fileBrowserContext.currentPath.value) === parentPath) {
      fileBrowserContext.requestFocusEntryAfterRefresh(parentPath, entryPath);
    }
  }

  fileBrowserContext?.refresh();
}

async function startArchiveJob(
  request: Parameters<typeof archiveJobsStore.startJob>[0],
  operationLabel: string,
  displayName: string,
) {
  try {
    await archiveJobsStore.startJob(request, {
      label: operationLabel,
      displayPath: displayName,
      onComplete: async (detail) => {
        if (request.kind === 'compress') {
          afterArchiveComplete(detail);
          return;
        }

        if (detail?.resultPath) {
          const paths = [detail.resultPath];
          const archiveParent = request.kind === 'extractToNamedFolder' ? getParentPath(request.archivePath) : null;

          if (archiveParent) paths.push(joinPath(archiveParent, getPathDisplayName(detail.resultPath)));

          // Folders that show their size were measured while the archive was still being unpacked.
          // A size the user is waiting for keeps counting, except for the target folder itself: that count
          // ran while its content changed.
          const folderPrefix = canonicalizePath(detail.resultPath).replace(/\/?$/, '/');
          const measuredPaths = [...dirSizesStore.sizes.keys()].filter(path =>
            path.startsWith(folderPrefix) && !dirSizesStore.isFullScanRunning(path));
          await dirSizesStore.refreshSizesAfterCopyMove([], detail.resultPath, measuredPaths);
          workspacesStore.handleDirectoryContentsChanged(paths, true);
        }

        afterArchiveComplete();
      },
    });
  }
  catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    const description = translateArchiveErrorMessage(message);
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('fileBrowser.archive.operationErrorTitle'),
          description,
        },
      },
      duration: 5000,
    });
  }
}

async function resolveArchiveOptions(archivePath: string): Promise<{
  password?: string;
  encoding?: string;
} | null> {
  try {
    const info = await invoke<{
      encrypted: boolean;
      encodingUndetermined: boolean;
      detectedEncoding?: string | null;
    }>('check_archive', { archivePath });

    if (!info.encrypted && !info.encodingUndetermined) {
      return {};
    }

    const options = await fileBrowserContext?.requestArchiveOptions(
      info.encrypted,
      info.encodingUndetermined,
      info.detectedEncoding ?? undefined,
    );

    if (!options) {
      return null;
    }

    return {
      password: options.password || undefined,
      encoding: options.encoding,
    };
  }
  catch (error) {
    const rawMessage = error instanceof Error ? error.message : String(error);
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('fileBrowser.archive.operationErrorTitle'),
          description: translateArchiveErrorMessage(rawMessage),
        },
      },
      duration: 5000,
    });
    return null;
  }
}

async function extractArchive(
  entry: DirEntry,
  destinationDir: string | null,
  operationLabel: string,
  archiveOptions: {
    password?: string;
    encoding?: string;
  },
) {
  const archivePath = entry.path;
  // Reading a large archive can take a while; closing the dialog stops the check.
  const checkJobId = uniqueId();
  let isChecking = true;
  const resolution = await fileBrowserContext?.requestConflictResolution(
    () =>
      invoke<ConflictItem[]>('check_extract_conflicts', {
        archivePath,
        destinationDir,
        encoding: archiveOptions.encoding,
        password: archiveOptions.password,
        jobId: checkJobId,
      }).finally(() => {
        isChecking = false;
      }),
    error => translateArchiveErrorMessage(error instanceof Error ? error.message : String(error)),
  );

  if (resolution === null) {
    if (isChecking) {
      void archiveJobsStore.cancelJob(checkJobId);
    }

    return;
  }

  const requestOptions = {
    archivePath,
    ...archiveOptions,
    perPathResolutions: resolution?.perPathResolutions,
  };

  await startArchiveJob(
    destinationDir === null
      ? {
          kind: 'extractToNamedFolder',
          ...requestOptions,
        }
      : {
          kind: 'extractHere',
          destinationDir,
          ...requestOptions,
        },
    operationLabel,
    entry.name,
  );
}

async function handleExtractHere() {
  const entry = archiveEntry.value;
  const destination = extractHereDestination.value;

  if (!entry || !destination) {
    return;
  }

  const opts = await resolveArchiveOptions(entry.path);

  if (opts === null) {
    return;
  }

  await extractArchive(entry, destination, t('fileBrowser.archive.extractHere'), opts);
}

async function handleExtractToNamedFolder() {
  const entry = archiveEntry.value;

  if (!entry) {
    return;
  }

  const operationLabel = t('fileBrowser.archive.extractToNamedFolder', {
    folderName: `${archiveStemForExtractLabel.value}/`,
  });
  const opts = await resolveArchiveOptions(entry.path);

  if (opts === null) {
    return;
  }

  await extractArchive(entry, null, operationLabel, opts);
}

async function handleExtractToPicker() {
  const entry = archiveEntry.value;

  if (!entry) {
    return;
  }

  const opts = await resolveArchiveOptions(entry.path);

  if (opts === null) {
    return;
  }

  const picked = await openDialog({
    directory: true,
    multiple: false,
    title: t('fileBrowser.archive.pickExtractFolderTitle'),
  });

  if (picked === null || picked === undefined) {
    return;
  }

  const destinationDir = typeof picked === 'string' ? picked : picked[0];

  if (!destinationDir) {
    return;
  }

  await extractArchive(
    entry,
    destinationDir,
    t('fileBrowser.archive.extractToPicker'),
    opts,
  );
}

async function handleCompressQuick() {
  if (props.selectedEntries.length === 0) {
    return;
  }

  const parentPath = compressDestinationParentDirectory.value;

  if (!parentPath) {
    return;
  }

  const separator = parentPath.includes('\\') ? '\\' : '/';
  const destinationPath = `${parentPath}${separator}${quickCompressZipFileName.value}`;

  const sourcePaths = props.selectedEntries.map(entry => entry.path);

  await startArchiveJob(
    {
      kind: 'compress',
      sourcePaths,
      destinationPath,
    },
    t('fileBrowser.archive.compressQuick', {
      name: quickCompressZipFileName.value,
    }),
    quickCompressZipFileName.value,
  );
}

async function handleCompressWithDialog() {
  if (props.selectedEntries.length === 0) {
    return;
  }

  const savedPath = await saveDialog({
    title: t('fileBrowser.archive.saveArchiveTitle'),
    defaultPath: defaultSaveArchivePath.value,
    filters: CREATABLE_ARCHIVE_EXTENSIONS.map(extension => ({
      name: extension === 'zip' ? t('fileBrowser.archive.zipFilterName') : extension,
      extensions: [extension],
    })),
  });

  if (!savedPath) {
    return;
  }

  const sourcePaths = props.selectedEntries.map(entry => entry.path);

  await startArchiveJob(
    {
      kind: 'compress',
      sourcePaths,
      destinationPath: savedPath,
    },
    t('fileBrowser.archive.compressWithDialog'),
    quickCompressZipFileName.value,
  );
}
</script>

<template>
  <ContextMenuSub v-if="showExtractSubmenu">
    <ContextMenuSubTrigger class="file-browser-archive-submenu__trigger">
      <PackageOpenIcon :size="16" />
      <span>{{ t('fileBrowser.archive.extract') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent class="file-browser-archive-submenu">
      <ContextMenuItem
        :disabled="!extractHereDestination"
        @select="handleExtractHere"
      >
        {{ t('fileBrowser.archive.extractHere') }}
      </ContextMenuItem>
      <ContextMenuItem @select="handleExtractToNamedFolder">
        {{
          t('fileBrowser.archive.extractToNamedFolder', {
            folderName: `${archiveStemForExtractLabel}/`,
          })
        }}
      </ContextMenuItem>
      <ContextMenuItem @select="handleExtractToPicker">
        {{ t('fileBrowser.archive.extractToPicker') }}
      </ContextMenuItem>
    </ContextMenuSubContent>
  </ContextMenuSub>

  <ContextMenuSub v-if="showCompressSubmenu">
    <ContextMenuSubTrigger class="file-browser-archive-submenu__trigger">
      <FileArchiveIcon :size="16" />
      <span>{{ t('fileBrowser.archive.compress') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent class="file-browser-archive-submenu">
      <ContextMenuItem @select="handleCompressWithDialog">
        {{ t('fileBrowser.archive.compressWithDialog') }}
      </ContextMenuItem>
      <ContextMenuItem @select="handleCompressQuick">
        {{
          t('fileBrowser.archive.compressQuick', {
            name: quickCompressZipFileName,
          })
        }}
      </ContextMenuItem>
    </ContextMenuSubContent>
  </ContextMenuSub>
</template>

<style>
.file-browser-archive-submenu {
  min-width: 220px;
  padding: 8px;
}

.file-browser-archive-submenu__trigger {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
