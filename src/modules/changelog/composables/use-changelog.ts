// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, computed } from 'vue';
import { getVersion } from '@tauri-apps/api/app';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import changelogContent from '@/../CHANGELOG.md?raw';

export interface ReleaseFeature {
  title: string;
  description: string;
}

export interface Release {
  version: string;
  date: string;
  summary: string;
  contents: string;
  features: ReleaseFeature[];
}

function parseChangelog(markdown: string): Release[] {
  const releases: Release[] = [];
  const releasePattern = /^## \[([^\]]+)\] - (.+)$/gm;
  const releaseMatches = [...markdown.matchAll(releasePattern)];

  for (let releaseIndex = 0; releaseIndex < releaseMatches.length; releaseIndex++) {
    const match = releaseMatches[releaseIndex];
    const version = match[1];
    const date = match[2];
    const startIndex = match.index! + match[0].length;
    const endIndex = releaseMatches[releaseIndex + 1]?.index ?? markdown.length;
    const releaseContent = markdown.slice(startIndex, endIndex).trim();

    const lines = joinWrappedLines(releaseContent.split('\n'));
    let summary = '';
    const contents: string[] = [];
    const features: ReleaseFeature[] = [];

    let currentFeatureTitle = '';
    let currentFeatureContent: string[] = [];

    for (const line of lines) {
      const trimmedLine = line.trim();

      if (trimmedLine === '---') {
        continue;
      }

      const featureMatch = trimmedLine.match(/^### (.+)$/);

      if (featureMatch) {
        if (currentFeatureTitle) {
          features.push(parseFeature(currentFeatureTitle, currentFeatureContent.join('\n')));
        }

        currentFeatureTitle = featureMatch[1];
        currentFeatureContent = [];
        continue;
      }

      if (currentFeatureTitle) {
        if (trimmedLine) {
          currentFeatureContent.push(/^\s*-\s/.test(line) ? line : trimmedLine);
        }
      }
      else if (trimmedLine && !summary) {
        summary = trimmedLine;
      }
      else if (trimmedLine) {
        contents.push(/^\s*-\s/.test(line) ? line : trimmedLine);
      }
    }

    if (currentFeatureTitle) {
      features.push(parseFeature(currentFeatureTitle, currentFeatureContent.join('\n')));
    }

    releases.push({
      version,
      date,
      summary,
      contents: contents.join('\n'),
      features,
    });
  }

  return releases;
}

/** Joins lines that only continue the paragraph or list item above (Markdown soft wraps). */
export function joinWrappedLines(lines: string[]): string[] {
  const joined: string[] = [];

  for (const line of lines) {
    const trimmedLine = line.trim();
    const previous = joined.at(-1)?.trim();
    const startsBlock = /^(-\s|#|!\[|<|---)/.test(trimmedLine);

    if (trimmedLine && previous && !startsBlock && !/^(#|!\[|<|---)/.test(previous)) {
      joined[joined.length - 1] += ` ${trimmedLine}`;
    }
    else {
      joined.push(line);
    }
  }

  return joined;
}

function parseFeature(title: string, content: string): ReleaseFeature {
  return {
    title,
    description: content,
  };
}

const releases = ref<Release[]>(parseChangelog(changelogContent));
const isOpen = ref(false);
const appVersion = ref<string>('');
const isInitialized = ref(false);

export function useChangelog() {
  const userSettingsStore = useUserSettingsStore();

  const currentRelease = computed(() => {
    return releases.value.find(release => release.version === appVersion.value) || releases.value[0];
  });

  const hasUnseenUpdate = computed(() => {
    if (!appVersion.value) {
      return false;
    }

    const lastSeenVersion = userSettingsStore.userSettings.changelog?.lastSeenVersion;
    const hasReleaseNotes = releases.value.some(release => release.version === appVersion.value);
    return hasReleaseNotes && lastSeenVersion !== appVersion.value;
  });

  const shouldAutoShow = computed(() => {
    return userSettingsStore.userSettings.changelog?.showOnUpdate ?? true;
  });

  async function init() {
    if (isInitialized.value) {
      return;
    }

    try {
      appVersion.value = await getVersion();
      isInitialized.value = true;
    }
    catch (error) {
      console.error('Failed to get app version:', error);
      appVersion.value = releases.value[0]?.version || '';
      isInitialized.value = true;
    }
  }

  function open() {
    isOpen.value = true;
  }

  function close() {
    isOpen.value = false;
  }

  async function markAsSeen() {
    if (appVersion.value) {
      await userSettingsStore.set('changelog.lastSeenVersion', appVersion.value);
    }
  }

  async function checkAndShowChangelog() {
    await init();

    if (shouldAutoShow.value && hasUnseenUpdate.value) {
      open();
      await markAsSeen();
    }
  }

  return {
    isOpen,
    appVersion,
    releases,
    currentRelease,
    hasUnseenUpdate,
    shouldAutoShow,
    init,
    open,
    close,
    markAsSeen,
    checkAndShowChangelog,
  };
}
