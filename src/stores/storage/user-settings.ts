// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import cloneDeep from 'lodash.clonedeep';
import { defineStore } from 'pinia';
import { LazyStore } from '@tauri-apps/plugin-store';
import { ref, computed, watch } from 'vue';
import type {
  UserSettings,
  LocalizationLanguage,
  NavigatorFolderSettingsMap,
  UserSettingsPath,
  UserSettingsValue,
  InfusionPageSettings,
  VisualFiltersSettings,
  Theme,
} from '@/types/user-settings';
import {
  backgroundMedia,
  DEFAULT_BACKGROUND_FILE_NAME,
} from '@/data/background-media';
import { normalizeThemeSelection } from '@/modules/themes/registry';
import { createDefaultAppearance, loadSafeMode, normalizeAppearance } from '@/modules/appearance';
import { useTheme } from './composables/use-theme';
import type { ThemeTransitionOrigin } from './composables/use-theme';
import { useUserPathsStore } from './user-paths';
import type { MovedPathPair } from '@/stores/runtime/clipboard';
import { invoke } from '@tauri-apps/api/core';
import { activateLocale, i18n } from '@/localization';
import { getLanguage } from '@/localization/data';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  buildAllowedUserSettingsStorageKeys,
  DEFAULT_TOOLTIP_DELAY_MS,
  migrateUserSettingsStorage,
  USER_SETTINGS_SCHEMA_VERSION_KEY,
  USER_SETTINGS_SCHEMA_VERSION,
} from '@/stores/schemas/user-settings';
import { DEFAULT_AUTO_PREVIEW_MAX_SIZE_MB } from '@/modules/navigator/components/info-panel/utils/info-panel-preview-gate';
import {
  DEFAULT_INFUSION_BLEND_MODE,
  DEFAULT_INFUSION_BLEND_TARGET,
  DEFAULT_INFUSION_BLEND_TINT,
  normalizeInfusionBlendSettings,
} from '@/utils/infusion-blend';
import {
  canUseStartupStorageFastPath,
  getStartupStorageFile,
  getStartupStorageRecord,
  type StartupStorageFileBootstrap,
} from './utils/startup-storage-bootstrap';
import { BUILTIN_NAVIGATOR_ICON_THEME_IDS } from '@/types/icon-theme';
import {
  getStoredNavigatorFolderSettingsMap,
  remapNavigatorFolderSettingsPaths,
  removeNavigatorFolderSettingsPaths,
  type StoredNavigatorFolderSettingsMap,
} from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { parseNetworkLocation } from '@/types/network-location';
import { createDefaultTerminalSettings } from '@/utils/default-terminal';
import { LAN_SHARE_DEFAULT_HOST_NAME } from '@/utils/lan-share';
import { createOwnWriteTracker, stableStringify } from './utils/shared-store-sync';

export const USER_SETTINGS_THEME_CHANGED_EVENT = 'user-settings:theme-changed';
export const USER_SETTINGS_INFO_PANEL_SHOW_CHANGED_EVENT = 'user-settings:info-panel-show-changed';

// The preset and the Glyph switch decide light or dark too, so they travel with the theme
type ThemeChangedEventPayload = {
  theme: Theme;
  preset: string;
  glyphPalette: boolean;
};

type InfoPanelShowChangedEventPayload = {
  show: boolean;
};

export const useUserSettingsStore = defineStore('userSettings', () => {
  const userPathsStore = useUserPathsStore();

  const userSettingsStorage = ref<LazyStore | null>(null);
  const userSettingsDefault = ref<UserSettings | null>(null);
  const themeTransitionOrigin = ref<ThemeTransitionOrigin | null>(null);
  const themeTransitionsEnabled = ref(false);
  const themeChangeEventUnlisten = ref<UnlistenFn | null>(null);
  const infoPanelShowChangeEventUnlisten = ref<UnlistenFn | null>(null);
  const allowedUserSettingsStorageKeys = ref<Set<string>>(new Set());
  const userSettings = ref<UserSettings>({
    language: {
      name: 'English',
      locale: 'en',
      isHumanReviewed: true,
      isRtl: false,
    },
    theme: 'dark',
    appearance: createDefaultAppearance(),
    transparentToolbars: false,
    dateTime: {
      month: 'short',
      regionalFormat: {
        code: 'en',
        name: 'English',
      },
      autoDetectRegionalFormat: true,
      hour12: false,
      showRelativeDates: true,
      properties: {
        showSeconds: false,
        showMilliseconds: false,
      },
    },
    navigator: {
      lastTabCloseBehavior: 'createDefaultTab',
      defaultDirectory: {
        kind: 'userHome',
        customPath: '',
      },
      boldActiveTabTitle: false,
      viewMode: 'details',
      infoPanel: {
        show: true,
        dynamicSize: false,
        widthPx: null,
        previewHeightPx: null,
        showFullSizeImagePreview: false,
        muteVideoPreviewByDefault: false,
        autoplayVideoPreview: false,
        autoPreviewFileTypes: {
          image: true,
          video: true,
          audio: true,
          pdf: true,
          text: true,
        },
        autoPreviewMaxSizeMb: DEFAULT_AUTO_PREVIEW_MAX_SIZE_MB,
      },
      navigationPanel: {
        show: false,
        widthPx: null,
      },
      showHiddenFiles: false,
      splitViewMode: 'split',
      folderSettings: {},
      folderIconTheme: BUILTIN_NAVIGATOR_ICON_THEME_IDS.system,
      fileIconTheme: BUILTIN_NAVIGATOR_ICON_THEME_IDS.default,
      listColumnVisibility: {
        kind: true,
        links: false,
        linkTarget: false,
        linkStatus: false,
        items: false,
        size: true,
        modified: true,
        created: false,
        tags: false,
      },
      listColumnFillWidth: true,
      listColumnWidths: {},
      listColumnFlexWeights: {},
      listColumnOrder: ['modified', 'kind', 'size', 'items', 'created', 'tags', 'links', 'linkStatus'],
      listSortColumn: null,
      listSortDirection: 'asc',
      gridSortColumn: 'name',
      gridSortDirection: 'asc',
      enableBoxSelection: true,
      increaseFileViewGaps: false,
      officePreviews: true,
      grouping: 'none',
      folderOrder: 'foldersFirst',
      rememberLastSearch: false,
      typeaheadMode: 'jump',
      typeaheadResetDelayMs: 1500,
    },
    UIZoomLevel: 1.0,
    galleryFolders: [],
    navPane: {
      widthPx: null,
    },
    showHomeBanner: true,
    homeBannerIndex: 0,
    homeBannerMediaId: DEFAULT_BACKGROUND_FILE_NAME,
    homeBannerPauseVideoWhenIdle: true,
    customBackgroundMedia: [],
    homeBannerPositions: {},
    homeBannerLayout: {
      imageSide: 'right',
      fit: 'cover',
      heightPx: 260,
      widthPercent: 100,
      imageMaxWidthPercent: 70,
      fadePercent: 0,
      showClock: true,
    },
    driveCard: {
      showSpaceIndicator: true,
      spaceIndicatorStyle: 'linearVertical',
    },
    clipboard: {
      showToolbarForExternalImages: true,
      showToolbarForExternalPaths: true,
    },
    stats: {
      trackLifetime: true,
    },
    userDirectories: {},
    infusion: {
      enabled: false,
      sameSettingsForAllPages: true,
      selectedPageToCustomize: '',
      pauseVideoWhenIdle: true,
      pages: {
        '': createDefaultInfusionPageSettings(),
        'home': createDefaultInfusionPageSettingsHome(),
        'navigator': createDefaultInfusionPageSettings(),
        'dashboard': createDefaultInfusionPageSettings(),
        'settings': createDefaultInfusionPageSettings(),
      },
    },
    visualFilters: createDefaultVisualFiltersSettings(),
    settingsCurrentTab: 'general',
    shortcuts: {},
    shortcutUserAlternateChordSlots: {},
    globalShortcuts: {},
    focusWindowOnDriveConnected: true,
    preventDropdownCloseFocusReturn: false,
    quickAccessOnHover: true,
    quickAccessSectionOrder: ['favorites', 'tagged'],
    networkLocations: [],
    tooltipDelayMs: DEFAULT_TOOLTIP_DELAY_MS,
    launchAtStartup: false,
    allowMultipleWindows: false,
    launchAtStartupHidden: false,
    startupPage: 'home',
    lastRoute: {
      name: 'home',
    },
    performance: {
      prelaunchQuickViewWindow: true,
      prelaunchPrintViewWindow: false,
      diagnosticsLog: true,
    },
    appUpdates: {
      autoCheck: true,
      lastCheckTimestamp: 0,
    },
    changelog: {
      showOnUpdate: true,
      lastSeenVersion: '',
    },
    terminal: createDefaultTerminalSettings(),
    lanShare: {
      hostName: LAN_SHARE_DEFAULT_HOST_NAME,
      mdns: false,
    },
  });

  function createDefaultInfusionBackground() {
    const media = backgroundMedia.find(item => item.fileName === DEFAULT_BACKGROUND_FILE_NAME)
      ?? backgroundMedia[0];
    const index = backgroundMedia.findIndex(item => item.fileName === media.fileName);

    return {
      type: media.type as 'image' | 'video',
      path: media.fileName,
      index: index >= 0 ? index : 0,
      mediaId: media.fileName,
    };
  }

  function createDefaultInfusionPageSettings(): InfusionPageSettings {
    const background = createDefaultInfusionBackground();

    return {
      blur: 64,
      mediaContrast: 100,
      mediaBrightness: 100,
      opacity: 15,
      noise: 5,
      noiseScale: 0.5,
      mixBlendMode: DEFAULT_INFUSION_BLEND_MODE,
      blendTarget: DEFAULT_INFUSION_BLEND_TARGET,
      blendTint: DEFAULT_INFUSION_BLEND_TINT,
      background,
    };
  }

  function createDefaultInfusionPageSettingsHome(): InfusionPageSettings {
    const background = createDefaultInfusionBackground();

    return {
      blur: 32,
      mediaContrast: 100,
      mediaBrightness: 100,
      opacity: 5,
      noise: 5,
      noiseScale: 0.5,
      mixBlendMode: DEFAULT_INFUSION_BLEND_MODE,
      blendTarget: DEFAULT_INFUSION_BLEND_TARGET,
      blendTint: DEFAULT_INFUSION_BLEND_TINT,
      background,
    };
  }

  function createDefaultVisualFiltersSettings(): VisualFiltersSettings {
    return {
      brightness: 100,
      contrast: 100,
    };
  }

  function clampVisualFilterValue(value: number): number {
    return Math.min(200, Math.max(80, value));
  }

  function applyBodyVisualFilters(visualFilters: Pick<VisualFiltersSettings, 'brightness' | 'contrast'>) {
    if (typeof document === 'undefined' || !document.documentElement) {
      return;
    }

    const brightness = clampVisualFilterValue(visualFilters.brightness);
    const contrast = clampVisualFilterValue(visualFilters.contrast);

    document.documentElement.style.setProperty('--vela-visual-filter-brightness', String(brightness));
    document.documentElement.style.setProperty('--vela-visual-filter-contrast', String(contrast));
  }

  const themeSettingRef = computed(() => userSettings.value.theme);
  const normalizedThemeSelection = computed(() => normalizeThemeSelection(userSettings.value.theme));
  const { applyStoredTheme } = useTheme(
    themeSettingRef,
    themeTransitionOrigin,
    themeTransitionsEnabled,
    computed(() => userSettings.value.appearance),
  );

  watch(
    () => [
      userSettings.value.visualFilters.brightness,
      userSettings.value.visualFilters.contrast,
    ] as const,
    ([brightness, contrast]) => {
      applyBodyVisualFilters({
        brightness,
        contrast,
      });
    },
    { immediate: true },
  );

  watch(normalizedThemeSelection, (normalizedTheme) => {
    if (normalizedTheme === userSettings.value.theme) {
      return;
    }

    void set('theme', normalizedTheme);
  });

  function applyUserSettingsEntries(settingsEntries: Iterable<[string, unknown]>) {
    for (const [key, value] of settingsEntries) {
      if (key === USER_SETTINGS_SCHEMA_VERSION_KEY) {
        continue;
      }

      const normalizedKey = normalizeStorageKeyToMemory(key);

      if (!allowedUserSettingsStorageKeys.value.has(normalizedKey)) {
        continue;
      }

      if (normalizedKey === 'networkLocations') {
        userSettings.value.networkLocations = Array.isArray(value)
          ? value.map(parseNetworkLocation).filter(location => location !== null)
          : [];
        continue;
      }

      setNestedValue(userSettings.value as Record<string, unknown>, normalizedKey, value);
    }

    normalizeInfusionPagesBlendSettings();
    userSettings.value.appearance = normalizeAppearance(userSettings.value.appearance);
  }

  function normalizeInfusionPagesBlendSettings() {
    const pages = userSettings.value.infusion?.pages;

    if (!pages) {
      return;
    }

    for (const pageSettings of Object.values(pages)) {
      if (!pageSettings || typeof pageSettings !== 'object') {
        continue;
      }

      Object.assign(pageSettings, normalizeInfusionBlendSettings(pageSettings));
    }
  }

  async function loadUserSettings() {
    try {
      const settings = await userSettingsStorage.value?.entries();

      if (!settings || settings.length === 0) {
        return;
      }

      applyUserSettingsEntries(settings);
    }
    catch (error) {
      console.error('Failed to load user settings:', error);
    }
  }

  function normalizeStorageKeyToMemory(key: string): string {
    return key.replace('infusion.pages.global.', 'infusion.pages..');
  }

  function setNestedValue(obj: Record<string, unknown>, path: string, value: unknown) {
    const keys = path.split('.');
    let current = obj;

    for (let keyIndex = 0; keyIndex < keys.length - 1; keyIndex++) {
      const key = keys[keyIndex];

      if (current[key] === undefined || typeof current[key] !== 'object') {
        current[key] = {};
      }

      current = current[key] as Record<string, unknown>;
    }

    current[keys[keys.length - 1]] = value;
  }

  function getNestedValue(path: string): unknown {
    return path.split('.').reduce<unknown>(
      (current, key) => (current as Record<string, unknown> | undefined)?.[key],
      userSettings.value,
    );
  }

  const ownWrites = createOwnWriteTracker();

  // All windows share one settings store in Rust: with further windows allowed, a setting changed
  // in one window shows in the others. A window's own writes come back too and are skipped.
  async function listenForSettingsChangesOfOtherWindows(storage: Pick<LazyStore, 'onChange'>) {
    try {
      await storage.onChange((key, value) => {
        // The switch itself always syncs, so turning it on in a further window reaches the main window
        if (ownWrites.isOwnEcho(key) || (!userSettings.value.allowMultipleWindows && key !== 'allowMultipleWindows')) {
          return;
        }

        if (value === undefined || key === USER_SETTINGS_SCHEMA_VERSION_KEY) {
          return;
        }

        if (stableStringify(getNestedValue(normalizeStorageKeyToMemory(key))) !== stableStringify(value)) {
          applyUserSettingsEntries([[key, value]]);

          if (key === 'language') {
            void initLanguage();
          }
        }
      });
    }
    catch (error) {
      console.error('Failed to listen for settings changes:', error);
    }
  }

  async function initUserSettings() {
    try {
      if (!userSettingsStorage.value) {
        userSettingsStorage.value = await new LazyStore(userPathsStore.customPaths.appUserDataSettingsPath);
        await userSettingsStorage.value.save();
        await listenForSettingsChangesOfOtherWindows(userSettingsStorage.value);
      }

      if (!userSettingsDefault.value) {
        userSettingsDefault.value = cloneDeep(userSettings.value);
      }

      if (userSettingsDefault.value && allowedUserSettingsStorageKeys.value.size === 0) {
        allowedUserSettingsStorageKeys.value = buildAllowedUserSettingsStorageKeys(userSettingsDefault.value);
      }
    }
    catch (error) {
      console.error('Failed to initialize user settings storage:', error);
    }
  }

  async function setUserSettingsStorage(key: string, value: unknown) {
    try {
      const storage = userSettingsStorage.value;

      if (storage) {
        await ownWrites.write(key, () => storage.set(key, value));
        await storage.save();
      }
    }
    catch (error: unknown) {
      console.error(`Failed to save to storage: ${key}: ${value}`, error);
    }
  }

  async function broadcastThemeChange(theme: Theme) {
    try {
      const { preset, glyphPalette } = userSettings.value.appearance;
      await emit(USER_SETTINGS_THEME_CHANGED_EVENT, {
        theme,
        preset,
        glyphPalette,
      } satisfies ThemeChangedEventPayload);
    }
    catch (error) {
      console.error('Failed to broadcast theme change:', error);
    }
  }

  async function broadcastInfoPanelShowChange(show: boolean) {
    try {
      await emit(USER_SETTINGS_INFO_PANEL_SHOW_CHANGED_EVENT, { show } satisfies InfoPanelShowChangedEventPayload);
    }
    catch (error) {
      console.error('Failed to broadcast info panel visibility:', error);
    }
  }

  async function ensureThemeChangeListener() {
    if (themeChangeEventUnlisten.value) {
      return;
    }

    try {
      themeChangeEventUnlisten.value = await listen<ThemeChangedEventPayload>(
        USER_SETTINGS_THEME_CHANGED_EVENT,
        (event) => {
          const { theme, preset, glyphPalette } = event.payload;
          const appearance = userSettings.value.appearance;

          // Applied together (and not saved, the sender did), so one change is one apply
          if (typeof preset === 'string' && typeof glyphPalette === 'boolean') {
            if (appearance.preset !== preset) {
              appearance.preset = preset;
            }

            if (appearance.glyphPalette !== glyphPalette) {
              appearance.glyphPalette = glyphPalette;
            }
          }

          if (theme !== userSettings.value.theme) {
            userSettings.value.theme = theme;
          }
        },
      );
    }
    catch (error) {
      console.error('Failed to listen for theme changes:', error);
    }
  }

  async function ensureInfoPanelShowChangeListener() {
    if (infoPanelShowChangeEventUnlisten.value) {
      return;
    }

    try {
      infoPanelShowChangeEventUnlisten.value = await listen<InfoPanelShowChangedEventPayload>(
        USER_SETTINGS_INFO_PANEL_SHOW_CHANGED_EVENT,
        (event) => {
          if (event.payload.show === userSettings.value.navigator.infoPanel.show) {
            return;
          }

          userSettings.value.navigator.infoPanel.show = event.payload.show;
        },
      );
    }
    catch (error) {
      console.error('Failed to listen for info panel visibility changes:', error);
    }
  }

  function applyTextDirection(locale: string) {
    // Resolve the canonical language definition so the text direction stays
    // correct even if older stored settings predate the `isRtl` flag.
    const language = getLanguage(locale);
    const isRtl = language?.isRtl ?? false;
    const root = document.documentElement;
    root.setAttribute('dir', isRtl ? 'rtl' : 'ltr');
    root.setAttribute('lang', locale);
  }

  async function setLanguage(newLanguage: LocalizationLanguage) {
    userSettings.value.language = newLanguage;
    await Promise.all([initLanguage(), setUserSettingsStorage('language', newLanguage)]);
  }

  function initTheme() {
    applyStoredTheme();
  }

  function setThemeTransitionOrigin(origin: ThemeTransitionOrigin | null) {
    themeTransitionOrigin.value = origin;
  }

  async function initLanguage() {
    await activateLocale(userSettings.value.language.locale);
    applyTextDirection(i18n.global.locale.value);
  }

  async function initZoom() {
    const webview = getCurrentWebview();
    const zoomLevel = userSettings.value.UIZoomLevel ?? 1.0;
    await webview.setZoom(zoomLevel);
  }

  function applySettingValue(key: string, value: unknown) {
    const keys = key.split('.');
    let current: Record<string, unknown> = userSettings.value as Record<string, unknown>;

    for (let keyIndex = 0; keyIndex < keys.length - 1; keyIndex++) {
      current = current[keys[keyIndex]] as Record<string, unknown>;
    }

    current[keys[keys.length - 1]] = value;
  }

  async function set<P extends UserSettingsPath>(key: P, value: UserSettingsValue<P>) {
    applySettingValue(key, value);

    if (key === 'theme') {
      await broadcastThemeChange(value as Theme);
    }

    if (key === 'navigator.infoPanel.show') {
      await broadcastInfoPanelShowChange(value as boolean);
    }

    await setUserSettingsStorage(key, value);
  }

  async function toggleInfoPanel() {
    await set('navigator.infoPanel.show', !userSettings.value.navigator.infoPanel.show);
  }

  async function setMany(entries: Array<{
    key: UserSettingsPath;
    value: unknown;
  }>) {
    if (entries.length === 0) {
      return;
    }

    for (const entry of entries) {
      applySettingValue(entry.key, entry.value);

      if (entry.key === 'theme') {
        await broadcastThemeChange(entry.value as Theme);
      }

      if (entry.key === 'navigator.infoPanel.show' && typeof entry.value === 'boolean') {
        await broadcastInfoPanelShowChange(entry.value);
      }
    }

    const storage = userSettingsStorage.value;

    if (!storage) {
      return;
    }

    for (const entry of entries) {
      await ownWrites.write(entry.key, () => storage.set(entry.key, entry.value));
    }

    await storage.save();
  }

  let folderSettingsWriteQueue: Promise<void> = Promise.resolve();

  async function updateFolderSettings(
    mutator: (currentMap: StoredNavigatorFolderSettingsMap) => StoredNavigatorFolderSettingsMap | null,
  ) {
    const run = folderSettingsWriteQueue.then(async () => {
      const nextMap = mutator(getStoredNavigatorFolderSettingsMap(userSettings.value.navigator));

      if (!nextMap) {
        return;
      }

      await set('navigator.folderSettings', nextMap as NavigatorFolderSettingsMap);
    });

    folderSettingsWriteQueue = run.then(() => undefined, () => undefined);
    await run;
  }

  async function handlePathRenamed(oldPath: string, newPath: string) {
    await updateFolderSettings(() => {
      const folderSettings = userSettings.value.navigator.folderSettings;

      if (!folderSettings || typeof folderSettings !== 'object') {
        return null;
      }

      return remapNavigatorFolderSettingsPaths(
        folderSettings as StoredNavigatorFolderSettingsMap,
        oldPath,
        newPath,
      );
    });
  }

  /** One write for all pairs; within one call no new path is the old path of another pair. */
  async function handlePathsMoved(movedPaths: MovedPathPair[]) {
    await updateFolderSettings(() => {
      const folderSettings = userSettings.value.navigator.folderSettings;

      if (!folderSettings || typeof folderSettings !== 'object') {
        return null;
      }

      let current = folderSettings as StoredNavigatorFolderSettingsMap;
      let changed = false;

      for (const { from, to } of movedPaths) {
        const next = remapNavigatorFolderSettingsPaths(current, from, to);

        if (next) {
          current = next;
          changed = true;
        }
      }

      return changed ? current : null;
    });
  }

  function getFolderSettingsUnderPaths(paths: string[]): StoredNavigatorFolderSettingsMap {
    const currentMap = getStoredNavigatorFolderSettingsMap(userSettings.value.navigator);
    const remainingMap = removeNavigatorFolderSettingsPaths(currentMap, paths) ?? currentMap;

    return Object.fromEntries(
      Object.entries(currentMap).filter(([path]) => !(path in remainingMap)),
    );
  }

  async function restoreFolderSettings(folderSettings: StoredNavigatorFolderSettingsMap) {
    if (Object.keys(folderSettings).length === 0) {
      return;
    }

    await updateFolderSettings(currentMap => ({
      ...folderSettings,
      ...currentMap,
    }));
  }

  async function handlePathsDeleted(deletedPaths: string[]) {
    await updateFolderSettings(currentMap => (
      removeNavigatorFolderSettingsPaths(currentMap, deletedPaths)
    ));
  }

  function hydrateUserSettingsFromBootstrap(bootstrapFile?: StartupStorageFileBootstrap): boolean {
    if (!canUseStartupStorageFastPath(bootstrapFile, USER_SETTINGS_SCHEMA_VERSION)) {
      return false;
    }

    const bootstrapRecord = getStartupStorageRecord(bootstrapFile);

    if (bootstrapRecord) {
      applyUserSettingsEntries(Object.entries(bootstrapRecord));
    }

    return true;
  }

  // The compositing check makes a GL context on Linux, so it waits until after the first paint
  // when the app is idle. A theme change before that is not animated.
  function checkThemeTransitions() {
    void invoke<boolean>('webview_compositing_disabled')
      .catch(() => false)
      .then((compositingDisabled) => {
        themeTransitionsEnabled.value = !compositingDisabled;
      });
  }

  function enableThemeTransitionsWhenIdle() {
    requestAnimationFrame(() => {
      if (typeof window.requestIdleCallback === 'function') {
        window.requestIdleCallback(checkThemeTransitions, { timeout: 2000 });
      }
      else {
        setTimeout(checkThemeTransitions, 500);
      }
    });
  }

  async function init(bootstrapFile?: StartupStorageFileBootstrap) {
    // Known before the stored custom CSS is applied
    const safeModeLoaded = loadSafeMode();
    const resolvedBootstrapFile = bootstrapFile ?? await getStartupStorageFile('userSettings');
    await initUserSettings();
    await safeModeLoaded;
    const loadedFromBootstrap = hydrateUserSettingsFromBootstrap(resolvedBootstrapFile);

    if (!loadedFromBootstrap && userSettingsStorage.value) {
      try {
        await migrateUserSettingsStorage(userSettingsStorage.value);
      }
      catch (error) {
        console.error('[UserSettings] Migration failed, loading with current storage state:', error);
      }
    }

    if (!loadedFromBootstrap) {
      await loadUserSettings();
    }
    else if (resolvedBootstrapFile?.status === 'missing') {
      // A new profile starts at the latest schema, so the next start does not migrate it from 0.
      await setUserSettingsStorage(USER_SETTINGS_SCHEMA_VERSION_KEY, USER_SETTINGS_SCHEMA_VERSION);
    }

    initTheme();
    enableThemeTransitionsWhenIdle();
    await ensureThemeChangeListener();
    await ensureInfoPanelShowChangeListener();
    await initLanguage();
    await initZoom();
  }

  return {
    userSettings,
    userSettingsDefault,
    init,
    set,
    setMany,
    updateFolderSettings,
    setUserSettingsStorage,
    setLanguage,
    setThemeTransitionOrigin,
    toggleInfoPanel,
    handlePathRenamed,
    handlePathsMoved,
    getFolderSettingsUnderPaths,
    restoreFolderSettings,
    handlePathsDeleted,
  };
});
