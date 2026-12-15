// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { NetworkLocation } from '@/types/network-location';

type NestedPaths<T, K extends keyof T = keyof T> = K extends string
  ? T[K] extends Record<string, unknown>
    ? T[K] extends unknown[]
      ? K
      : K | `${K}.${NestedPaths<T[K]>}`
    : K
  : never;

type GetNestedValue<T, P extends string> = P extends keyof T
  ? T[P]
  : P extends `${infer K}.${infer Rest}`
    ? K extends keyof T
      ? GetNestedValue<T[K], Rest>
      : never
    : never;

export type UserSettingsPath = NestedPaths<UserSettings>;

export type UserSettingsValue<P extends UserSettingsPath> = GetNestedValue<UserSettings, P>;

export type HomeBannerPosition = {
  positionX: number;
  positionY: number;
  zoom: number;
};

export type HomeBannerPositions = Record<string, HomeBannerPosition>;

export type HomeBannerImageSide = 'right' | 'left' | 'full' | 'none';

export type HomeBannerLayout = {
  imageSide: HomeBannerImageSide;
  fit: 'cover' | 'contain';
  heightPx: number;
  widthPercent: number;
  imageMaxWidthPercent: number;
  fadePercent: number;
  showClock: boolean;
};

export type CustomBackgroundMediaItem = {
  path: string;
  id: string;
};

export type CustomBackgroundMedia = CustomBackgroundMediaItem[];

export type UserDirectoryCustomization = {
  title?: string;
  path?: string;
  icon?: string;
  deleted?: boolean;
};

export type UserDirectoriesCustomizations = Record<string, UserDirectoryCustomization>;

export type MixBlendMode
  = | 'normal'
    | 'darken'
    | 'multiply'
    | 'color-burn'
    | 'lighten'
    | 'screen'
    | 'color-dodge'
    | 'plus-lighter'
    | 'overlay'
    | 'soft-light'
    | 'hard-light'
    | 'difference'
    | 'exclusion'
    | 'color'
    | 'luminosity';

export type InfusionBlendTarget = 'ui' | 'fill';

export type InfusionPageSettings = {
  blur: number;
  mediaContrast: number;
  mediaBrightness: number;
  opacity: number;
  noise: number;
  noiseScale: number;
  mixBlendMode: MixBlendMode;
  blendTarget: InfusionBlendTarget;
  blendTint: string;
  background: {
    type: 'image' | 'video';
    path: string;
    index: number;
    mediaId?: string;
  };
};

export type InfusionPage = '' | 'home' | 'navigator' | 'dashboard' | 'settings';

export type InfusionSettings = {
  enabled: boolean;
  sameSettingsForAllPages: boolean;
  selectedPageToCustomize: InfusionPage;
  pauseVideoWhenIdle: boolean;
  pages: Record<InfusionPage, InfusionPageSettings>;
};

export type VisualFiltersSettings = {
  brightness: number;
  contrast: number;
};

export type ShortcutKeys = {
  ctrl?: boolean;
  alt?: boolean;
  shift?: boolean;
  meta?: boolean;
  key: string;
};

export type UserShortcutStoredValue = ShortcutKeys | Array<ShortcutKeys | null>;

export type ShortcutId
  = 'searchThisPc'
    | 'switchToHomePage'
    | 'switchToNavigatorPage'
    | 'switchToDashboardPage'
    | 'switchToSettingsPage'
    | 'navigatePageBack'
    | 'navigatePageForward'
    | 'leaveSettings'
    | 'toggleFilter'
    | 'searchSubfolders'
    | 'toggleSettingsSearch'
    | 'toggleCommandPalette'
    | 'toggleAddressBar'
    | 'openEntry'
    | 'toggleSplitView'
    | 'toggleNavigationPanel'
    | 'toggleInfoPanel'
    | 'createNewFile'
    | 'createNewDirectory'
    | 'copyCurrentDirectoryPath'
    | 'openCopiedPath'
    | 'copy'
    | 'cut'
    | 'paste'
    | 'pasteVerified'
    | 'selectAll'
    | 'delete'
    | 'deletePermanently'
    | 'rename'
    | 'undo'
    | 'redo'
    | 'escape'
    | 'quickView'
    | 'print'
    | 'properties'
    | 'openNewTab'
    | 'duplicateCurrentTab'
    | 'closeCurrentTab'
    | 'restoreLastClosedTab'
    | 'switchToNextTab'
    | 'switchToPreviousTab'
    | 'openTerminal'
    | 'openTerminalAdmin'
    | 'navigateUp'
    | 'navigateDown'
    | 'navigateLeft'
    | 'navigateRight'
    | 'navigateFirst'
    | 'navigateLast'
    | 'openSelected'
    | 'navigateHistoryBack'
    | 'navigateHistoryForward'
    | 'goUpDirectory'
    | 'switchToLeftPane'
    | 'switchToRightPane'
    | 'switchToUpperPane'
    | 'switchToLowerPane'
    | 'splitPaneRight'
    | 'splitPaneDown'
    | 'closePane'
    | 'copyToOtherPane'
    | 'moveToOtherPane'
    | 'reloadCurrentDirectory'
    | 'uiZoomIncrease'
    | 'uiZoomDecrease'
    | 'toggleFullscreen'
    | NavigatorViewModeShortcutId;

export type NavigatorViewModeShortcutId = `viewMode${Capitalize<NavigatorViewMode>}`;

export type UserShortcuts = Partial<Record<ShortcutId, UserShortcutStoredValue>>;

export type ShortcutUserAlternateChordSlots = Partial<Record<ShortcutId, number[]>>;

export type GlobalShortcutId = 'launchApp';

export type UserGlobalShortcuts = Partial<Record<GlobalShortcutId, string>>;

export type AppUpdatesSettings = {
  autoCheck: boolean;
  lastCheckTimestamp: number;
};

export type ChangelogSettings = {
  showOnUpdate: boolean;
  lastSeenVersion: string;
};

export type DefaultTerminalMode = 'system' | 'detected' | 'custom';

export type DefaultTerminalSettings = {
  mode: DefaultTerminalMode;
  terminalId: string;
  customCommand: string;
  customArgs: string;
};

export type PerformanceSettings = {
  prelaunchQuickViewWindow: boolean;
  prelaunchPrintViewWindow: boolean;
  /** Read by Rust at start (`diagnostics.rs`), so a change applies after a restart. */
  diagnosticsLog: boolean;
};

export type ClipboardSettings = {
  showToolbarForExternalImages: boolean;
  showToolbarForExternalPaths: boolean;
};

export type StatsSettings = {
  /** Count actions for the dashboard stats, badges and Wrapped. */
  trackLifetime: boolean;
};

export type QuickAccessSectionId = 'favorites' | 'tagged';

export type NavPanePlacement = 'left' | 'right' | 'hidden';

export type AppearanceDensity = 'compact' | 'normal' | 'comfortable';

export type AppearanceBorders = 'none' | 'thin' | 'thick';

export type AppearanceIconStroke = 'thin' | 'normal' | 'bold';

/** Font family per role; an empty name keeps the bundled font. */
export type AppearanceFonts = {
  display: string;
  ui: string;
  mono: string;
};

/** Look and layout, read by the token layer (src/styles/tokens.css) and the app shell. */
export type AppearanceSettings = {
  /** Follow the live Glyph palette when glyph.json exists. */
  glyphPalette: boolean;
  /** Colour preset when Glyph is not live: '' follows the light/dark theme, else a Glyph scheme id. */
  preset: string;
  /** User overrides of design tokens, e.g. { '--vela-accent': '#2EC4B6', '--vela-row': '30px' }. Win over everything. */
  tokens: Record<string, string>;
  /** Extra CSS appended after all app styles. */
  customCss: string;
  /** Imported custom CSS stays off until the user turns it on. */
  customCssEnabled: boolean;
  fonts: AppearanceFonts;
  /** Default UI text size in px; every text size scales with it. */
  fontSize: number;
  density: AppearanceDensity;
  /** Corner radius in percent of the design (on top of Glyph's corners). 0 also squares the pills. */
  corners: number;
  /** Gap between panels and the window edge in px. */
  gap: number;
  borders: AppearanceBorders;
  /** Window and panel transparency in percent, 0 = opaque. */
  transparency: number;
  /** Backdrop blur of menus and dialogs in px, 0 = off (no backdrop-filter anywhere). */
  blur: number;
  animations: boolean;
  /** Animation duration in percent of the design, 50 = twice as fast. */
  animationSpeed: number;
  iconStroke: AppearanceIconStroke;
  /** File type icons of the built-in theme in their --vela-hue-* colours; off keeps them monochrome. */
  typeColors: boolean;
  layout: {
    navPane: NavPanePlacement;
    commandBar: boolean;
    statusBar: boolean;
  };
};

export type UserSettings = {
  language: LocalizationLanguage;
  theme: Theme;
  appearance: AppearanceSettings;
  transparentToolbars: boolean;
  dateTime: DateTime;
  navigator: UserSettingsNavigator;
  UIZoomLevel?: number;
  galleryFolders: string[];
  navPane: UserSettingsNavPane;
  showHomeBanner: boolean;
  homeBannerIndex: number;
  homeBannerMediaId: string;
  homeBannerPauseVideoWhenIdle: boolean;
  customBackgroundMedia: CustomBackgroundMedia;
  homeBannerPositions: HomeBannerPositions;
  homeBannerLayout: HomeBannerLayout;
  driveCard: DriveCardSettings;
  networkLocations: NetworkLocation[];
  clipboard: ClipboardSettings;
  stats: StatsSettings;
  userDirectories: UserDirectoriesCustomizations;
  infusion: InfusionSettings;
  visualFilters: VisualFiltersSettings;
  settingsCurrentTab: string;
  shortcuts?: UserShortcuts;
  shortcutUserAlternateChordSlots?: ShortcutUserAlternateChordSlots;
  globalShortcuts?: UserGlobalShortcuts;
  focusWindowOnDriveConnected: boolean;
  preventDropdownCloseFocusReturn: boolean;
  quickAccessOnHover: boolean;
  quickAccessSectionOrder: QuickAccessSectionId[];
  tooltipDelayMs: number;
  launchAtStartup: boolean;
  allowMultipleWindows: boolean;
  launchAtStartupHidden: boolean;
  startupPage: StartupPage;
  lastRoute: LastRoute;
  performance: PerformanceSettings;
  appUpdates: AppUpdatesSettings;
  changelog: ChangelogSettings;
  terminal: DefaultTerminalSettings;
  lanShare: LanShareSettings;
};

export type LanShareSettings = {
  /** mDNS name of the share links, without `.local`. */
  hostName: string;
  /** Announces `hostName.local` in the network while a share runs. */
  mdns: boolean;
};

export type DriveSpaceIndicatorStyle = 'linearVertical' | 'linearHorizontal' | 'linearHorizontalCentered' | 'circular';

export type DriveCardSettings = {
  showSpaceIndicator: boolean;
  spaceIndicatorStyle: DriveSpaceIndicatorStyle;
};

export type LocalizationLanguage = {
  name: string;
  locale: string;
  isHumanReviewed: boolean;
  isRtl: boolean;
};

export type BuiltinThemeId = 'light' | 'dark' | 'system';
export type Theme = BuiltinThemeId;
export type NavigatorIconTheme = string;

export type DateTime = {
  month: 'numeric' | 'short' | 'long';
  regionalFormat: {
    code: string;
    name: string;
  };
  autoDetectRegionalFormat: boolean;
  hour12: boolean;
  showRelativeDates: boolean;
  properties: {
    showSeconds: boolean;
    showMilliseconds: boolean;
  };
};

export type ListColumnVisibility = {
  kind: boolean;
  links: boolean;
  linkTarget: boolean;
  linkStatus: boolean;
  items: boolean;
  size: boolean;
  modified: boolean;
  created: boolean;
  tags: boolean;
};

export type ListColumnWidths = {
  name?: number;
  items?: number;
  size?: number;
  modified?: number;
  created?: number;
  tags?: number;
  kind?: number;
  links?: number;
  linkStatus?: number;
};

export type ListColumnFlexWeights = {
  name?: number;
  items?: number;
  size?: number;
  modified?: number;
  created?: number;
  tags?: number;
  kind?: number;
  links?: number;
  linkStatus?: number;
};

export type ListReorderableColumnId
  = | 'items'
    | 'size'
    | 'modified'
    | 'created'
    | 'tags'
    | 'kind'
    | 'links'
    | 'linkStatus';

export type ListColumnOrder = ListReorderableColumnId[];

export type ListSortColumn = 'name' | 'kind' | 'links' | 'items' | 'size' | 'modified' | 'created' | 'linkStatus' | 'tags';

export type ListSortDirection = 'asc' | 'desc';

export type LastTabCloseBehavior = 'createDefaultTab' | 'closeWindow' | 'navigateToHomePage';

export type StartupPage = 'last' | 'home' | 'dashboard' | 'navigator';

export type RestorableRouteName
  = 'home'
    | 'navigator'
    | 'dashboard'
    | 'settings';

export type LastRoute = {
  name: RestorableRouteName;
};

export type DefaultDirectoryKind = 'userHome' | 'locations' | 'custom';

export type DefaultDirectorySettings = {
  kind: DefaultDirectoryKind;
  customPath: string;
};

export type SplitViewMode = 'split' | 'linked';

/** View modes in the Windows View menu order; Ctrl+Shift+1 to 7 follow it. */
export const NAVIGATOR_VIEW_MODES = [
  'extraLargeIcons',
  'largeIcons',
  'mediumIcons',
  'smallIcons',
  'list',
  'details',
  'tiles',
] as const;

export type NavigatorViewMode = typeof NAVIGATOR_VIEW_MODES[number];

export function isNavigatorViewMode(value: unknown): value is NavigatorViewMode {
  return NAVIGATOR_VIEW_MODES.includes(value as NavigatorViewMode);
}

export const NAVIGATOR_GROUPINGS = ['none', 'kind', 'modified', 'size', 'name'] as const;

export type NavigatorGrouping = typeof NAVIGATOR_GROUPINGS[number];

export function isNavigatorGrouping(value: unknown): value is NavigatorGrouping {
  return NAVIGATOR_GROUPINGS.includes(value as NavigatorGrouping);
}

/** Where folders go in a sorted listing: above the files, below them, or mixed by the sort column. */
export const NAVIGATOR_FOLDER_ORDERS = ['foldersFirst', 'filesFirst', 'mixed'] as const;

export type NavigatorFolderOrder = typeof NAVIGATOR_FOLDER_ORDERS[number];

export function isNavigatorFolderOrder(value: unknown): value is NavigatorFolderOrder {
  return NAVIGATOR_FOLDER_ORDERS.includes(value as NavigatorFolderOrder);
}

export type NavigatorFolderSettings = {
  viewMode: NavigatorViewMode;
  listSortColumn: ListSortColumn | null;
  listSortDirection: ListSortDirection;
  gridSortColumn: ListSortColumn | null;
  gridSortDirection: ListSortDirection;
  showHiddenFiles: boolean;
  grouping: NavigatorGrouping;
  folderOrder: NavigatorFolderOrder;
};

/** What typing a name in a file list does: move the selection to a match, or filter the list. */
export type NavigatorTypeaheadMode = 'jump' | 'filter';

export type NavigatorFolderSettingsMap = Record<string, NavigatorFolderSettings>;

export type UserSettingsNavigator = {
  lastTabCloseBehavior: LastTabCloseBehavior;
  defaultDirectory: DefaultDirectorySettings;
  boldActiveTabTitle: boolean;
  viewMode: NavigatorViewMode;
  infoPanel: UserSettingsNavigatorInfoPanel;
  navigationPanel: UserSettingsNavigatorNavigationPanel;
  showHiddenFiles: boolean;
  splitViewMode: SplitViewMode;
  folderSettings: NavigatorFolderSettingsMap;
  folderIconTheme: NavigatorIconTheme;
  fileIconTheme: NavigatorIconTheme;
  listColumnVisibility: ListColumnVisibility;
  listColumnFillWidth: boolean;
  listColumnWidths: ListColumnWidths;
  listColumnFlexWeights: ListColumnFlexWeights;
  listColumnOrder: ListColumnOrder;
  listSortColumn: ListSortColumn | null;
  listSortDirection: ListSortDirection;
  gridSortColumn: ListSortColumn | null;
  gridSortDirection: ListSortDirection;
  enableBoxSelection: boolean;
  increaseFileViewGaps: boolean;
  /** Windows: page 1 of Office files without a stored picture, drawn by the installed Office. */
  officePreviews: boolean;
  grouping: NavigatorGrouping;
  folderOrder: NavigatorFolderOrder;
  rememberLastSearch: boolean;
  typeaheadMode: NavigatorTypeaheadMode;
  typeaheadResetDelayMs: number;
};

export type UserSettingsNavPane = {
  widthPx: number | null;
};

export type UserSettingsNavigatorNavigationPanel = {
  show: boolean;
  widthPx: number | null;
};

export type UserSettingsNavigatorInfoPanel = {
  show: boolean;
  dynamicSize: boolean;
  widthPx: number | null;
  previewHeightPx: number | null;
  showFullSizeImagePreview: boolean;
  muteVideoPreviewByDefault: boolean;
  autoplayVideoPreview: boolean;
  autoPreviewFileTypes: InfoPanelAutoPreviewFileTypes;
  autoPreviewMaxSizeMb: number;
};

export type InfoPanelPreviewFileType = 'image' | 'video' | 'audio' | 'pdf' | 'text';

export type InfoPanelAutoPreviewFileTypes = Record<InfoPanelPreviewFileType, boolean>;
