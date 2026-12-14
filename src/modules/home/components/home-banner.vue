<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue';
import { useAppStateStore } from '@/stores/runtime/app-state';
import { useAppWindowStore } from '@/stores/runtime/app-window';
import { useI18n } from 'vue-i18n';
import { useNow } from '@vueuse/core';
import {
  RefreshCwIcon,
  SettingsIcon,
  MoveIcon,
  RotateCcwIcon,
  ImageIcon,
} from '@lucide/vue';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserPathsStore } from '@/stores/storage/user-paths';
import { getPathDisplayName } from '@/utils/normalize-path';
import { useBackgroundMedia } from '@/modules/home/composables/use-background-media';
import { useTextDirection } from '@/composables/use-text-direction';

const BackgroundManagerDialog = defineAsyncComponent(
  () => import('@/components/ui/background-manager/background-manager-dialog.vue'),
);
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { ContextMenuShortcut } from '@/components/ui/context-menu';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover';
import { Button } from '@/components/ui/button';
import { Slider } from '@/components/ui/slider';
import { Switch } from '@/components/ui/switch';
import type { HomeBannerImageSide, HomeBannerLayout } from '@/types/user-settings';
import { DEFAULT_BACKGROUND_FILE_NAME } from '@/data/background-media';
import { useDropOverlayStore } from '@/stores/runtime/drop-overlay';
import { homeBannerStorageKeys } from '../background-storage-keys';

const dropOverlayStore = useDropOverlayStore();
const { t, locale } = useI18n();
const now = useNow({ interval: 1000 });
const clockText = computed(() => now.value.toLocaleTimeString(locale.value, {
  hour: '2-digit',
  minute: '2-digit',
  hour12: userSettingsStore.userSettings.dateTime.hour12,
}));
const dateText = computed(() => now.value.toLocaleDateString(locale.value, {
  weekday: 'long',
  day: 'numeric',
  month: 'long',
}));
const userSettingsStore = useUserSettingsStore();
const pathsStore = useUserPathsStore();
const userName = computed(() => getPathDisplayName(pathsStore.userPaths.homeDir));
const appStateStore = useAppStateStore();
const appWindowStore = useAppWindowStore();
const {
  currentItem,
  getPositionKey,
  getMediaUrl,
  selectMedia,
  resolveOffsetMediaSelection,
} = useBackgroundMedia();

const videoRef = ref<HTMLVideoElement | null>(null);
const isDropdownOpen = ref(false);
const isPositionPopoverOpen = ref(false);
const isMediaEditorOpen = ref(false);

watch(isMediaEditorOpen, (open) => {
  dropOverlayStore.setBackgroundManagerOpen(open);
}, { immediate: true });

// The built-in art is a plain dot grid; the banner draws that itself in the theme colours.
const currentMediaUrl = computed(() => {
  const item = currentItem.value;
  return item && item.kind !== 'builtin' ? getMediaUrl(item) : '';
});

const currentMediaType = computed(() => {
  const item = currentItem.value;
  if (!item) return 'image';
  return item.kind === 'builtin' ? item.data.type : item.type;
});

const currentPositionX = computed(() => {
  const item = currentItem.value;
  if (!item) return 50;
  return item.kind === 'builtin' ? item.data.positionX : 50;
});

const currentPositionY = computed(() => {
  const item = currentItem.value;
  if (!item) return 50;
  return item.kind === 'builtin' ? item.data.positionY : 50;
});

const positionKey = computed(() => {
  const item = currentItem.value;
  return item ? getPositionKey(item) : null;
});

const customPosition = computed(() => {
  const key = positionKey.value;
  return key ? userSettingsStore.userSettings.homeBannerPositions[key] : undefined;
});

const positionX = computed(() => customPosition.value?.positionX ?? currentPositionX.value);
const positionY = computed(() => customPosition.value?.positionY ?? currentPositionY.value);
const zoom = computed(() => customPosition.value?.zoom ?? 100);

const positionXArray = computed({
  get: () => [positionX.value],
  set: (value: number[]) => updateSetting('positionX', value[0]),
});

const positionYArray = computed({
  get: () => [positionY.value],
  set: (value: number[]) => updateSetting('positionY', value[0]),
});

const zoomArray = computed({
  get: () => [zoom.value],
  set: (value: number[]) => updateSetting('zoom', value[0]),
});

const layout = computed(() => userSettingsStore.userSettings.homeBannerLayout);

const imageSides: {
  value: HomeBannerImageSide;
  labelKey: string;
}[] = [
  {
    value: 'right',
    labelKey: 'home.bannerImageRight',
  },
  {
    value: 'left',
    labelKey: 'home.bannerImageLeft',
  },
  {
    value: 'full',
    labelKey: 'home.bannerImageFull',
  },
  {
    value: 'none',
    labelKey: 'home.bannerImageNone',
  },
];

const fitOptions: {
  value: HomeBannerLayout['fit'];
  labelKey: string;
}[] = [
  {
    value: 'cover',
    labelKey: 'home.bannerFitCover',
  },
  {
    value: 'contain',
    labelKey: 'home.bannerFitContain',
  },
];

function setLayout<K extends keyof HomeBannerLayout>(key: K, value: HomeBannerLayout[K]) {
  void userSettingsStore.set(`homeBannerLayout.${key}`, value as never);
}

function layoutSlider(key: 'heightPx' | 'widthPercent' | 'imageMaxWidthPercent' | 'fadePercent') {
  return computed({
    get: () => [layout.value[key]],
    set: (value: number[]) => setLayout(key, value[0]),
  });
}

const heightArray = layoutSlider('heightPx');
const widthArray = layoutSlider('widthPercent');
const imageMaxWidthArray = layoutSlider('imageMaxWidthPercent');
const fadeArray = layoutSlider('fadePercent');

const { inlineStartSide, inlineEndSide } = useTextDirection();

// The fade runs from the edge that faces the rest of the banner: the inner edge, or the bottom of a full image
const fadeDirection = computed(() => {
  const side = layout.value.imageSide;

  if (side === 'full') {
    return 'to top';
  }

  return `to ${side === 'left' ? inlineStartSide.value : inlineEndSide.value}`;
});

const bannerStyle = computed(() => ({
  height: `${layout.value.heightPx}px`,
  width: `calc((100% - 2 * var(--vela-space-5)) * ${layout.value.widthPercent / 100})`,
}));

// The media box takes the aspect ratio of the media, so a wider or zoomed window does not change the crop
const mediaAspectRatio = ref<number | null>(null);

watch(currentMediaUrl, () => {
  mediaAspectRatio.value = null;
});

function updateMediaAspectRatio(event: Event) {
  const media = event.target as HTMLImageElement | HTMLVideoElement;
  const [width, height] = media instanceof HTMLVideoElement
    ? [media.videoWidth, media.videoHeight]
    : [media.naturalWidth, media.naturalHeight];
  mediaAspectRatio.value = width > 0 && height > 0 ? width / height : null;
}

const mediaFadeStyle = computed(() => {
  const fade = layout.value.fadePercent;

  if (fade <= 0) {
    return {};
  }

  const mask = `linear-gradient(${fadeDirection.value}, transparent, #000 ${fade}%)`;
  return {
    maskImage: mask,
    WebkitMaskImage: mask,
  };
});

const mediaContainerStyle = computed(() => {
  if (layout.value.imageSide === 'full') {
    return mediaFadeStyle.value;
  }

  const maxWidth = `${layout.value.imageMaxWidthPercent}%`;
  const size = mediaAspectRatio.value
    ? {
        aspectRatio: String(mediaAspectRatio.value),
        maxWidth,
      }
    // Hidden until the media size is known, so the box does not jump after loading
    : {
        width: maxWidth,
        visibility: 'hidden' as const,
      };
  return {
    ...size,
    ...mediaFadeStyle.value,
  };
});

const mediaStyle = computed(() => ({
  objectFit: layout.value.fit,
  objectPosition: `${positionX.value}% ${positionY.value}%`,
  transform: `scale(${zoom.value / 100})`,
  transformOrigin: `${positionX.value}% ${positionY.value}%`,
}));

const setPreviousBackgroundShortcutText = computed(() => {
  return `Alt+${t('click')}`;
});

const isVideo = computed(() => currentMediaType.value === 'video');

const shouldPlayBannerVideo = computed(() => {
  if (!isVideo.value || !currentMediaUrl.value) {
    return false;
  }

  if (isPositionPopoverOpen.value) {
    return false;
  }

  if (userSettingsStore.userSettings.homeBannerPauseVideoWhenIdle) {
    if (appStateStore.isUserIdle || appWindowStore.isMainWindowMinimized) {
      return false;
    }
  }

  return true;
});

watch([shouldPlayBannerVideo, videoRef], ([shouldPlay]) => {
  const videoElement = videoRef.value;

  if (!videoElement || !isVideo.value) {
    return;
  }

  if (shouldPlay) {
    void videoElement.play().catch(() => {});
  }
  else {
    videoElement.pause();
  }
}, { immediate: true });

async function updateSetting(property: 'positionX' | 'positionY' | 'zoom', value: number) {
  const key = positionKey.value;
  if (!key) return;

  const currentPositions = { ...userSettingsStore.userSettings.homeBannerPositions };
  const existingPosition = currentPositions[key] ?? {
    positionX: currentPositionX.value,
    positionY: currentPositionY.value,
    zoom: 100,
  };

  currentPositions[key] = {
    ...existingPosition,
    [property]: value,
  };

  await userSettingsStore.set(homeBannerStorageKeys.positions, currentPositions);
}

async function resetPosition() {
  const key = positionKey.value;
  if (!key) return;

  const currentPositions = { ...userSettingsStore.userSettings.homeBannerPositions };
  delete currentPositions[key];
  await userSettingsStore.set(homeBannerStorageKeys.positions, currentPositions);
}

async function nextBanner() {
  const selection = resolveOffsetMediaSelection(
    {
      mediaId: userSettingsStore.userSettings.homeBannerMediaId,
      index: userSettingsStore.userSettings.homeBannerIndex,
    },
    1,
    {
      defaultMediaId: DEFAULT_BACKGROUND_FILE_NAME,
    },
  );

  if (!selection) {
    return;
  }

  await selectMedia(selection.index);
}

async function previousBanner() {
  const selection = resolveOffsetMediaSelection(
    {
      mediaId: userSettingsStore.userSettings.homeBannerMediaId,
      index: userSettingsStore.userSettings.homeBannerIndex,
    },
    -1,
    {
      defaultMediaId: DEFAULT_BACKGROUND_FILE_NAME,
    },
  );

  if (!selection) {
    return;
  }

  await selectMedia(selection.index);
}

async function handleClick(event: MouseEvent) {
  if (event.altKey) {
    await previousBanner();
  }
  else {
    await nextBanner();
  }
}

function handleDropdownOpenChange(open: boolean) {
  if (!open && isPositionPopoverOpen.value) {
    return;
  }

  isDropdownOpen.value = open;
}

function handlePositionPopoverOpenChange(open: boolean) {
  isPositionPopoverOpen.value = open;

  if (!open) {
    isDropdownOpen.value = false;
  }
}

function preventPopoverClose(event: Event) {
  event.preventDefault();
}
</script>

<template>
  <div
    class="home-banner"
    :class="`home-banner--image-${layout.imageSide}`"
    :style="bannerStyle"
  >
    <div
      v-if="layout.imageSide !== 'none'"
      class="home-banner__media-container"
      :class="{ 'home-banner__media-container--fit': mediaAspectRatio }"
      :style="mediaContainerStyle"
    >
      <img
        v-if="currentMediaType === 'image' && currentMediaUrl"
        :src="currentMediaUrl"
        :style="mediaStyle"
        class="home-banner__media"
        alt=""
        @load="updateMediaAspectRatio"
      >
      <video
        v-else-if="currentMediaType === 'video' && currentMediaUrl"
        ref="videoRef"
        :src="currentMediaUrl"
        :style="mediaStyle"
        class="home-banner__media"
        @loadedmetadata="updateMediaAspectRatio"
        autoplay
        loop
        muted
        playsinline
      />
    </div>

    <div
      v-if="layout.showClock"
      class="home-banner__clock"
    >
      <div class="vela-dot-text home-banner__time">
        {{ clockText }}
      </div>
      <div class="vela-label home-banner__date">
        {{ dateText }}
      </div>
      <p
        v-if="userName"
        class="home-banner__greeting"
      >
        {{ t('vela.home.greeting', { name: userName }) }}
      </p>
    </div>

    <div class="home-banner__actions">
      <Tooltip>
        <TooltipTrigger as-child>
          <Button
            variant="ghost"
            size="icon"
            class="home-banner__action-button"
            @click="handleClick($event)"
          >
            <RefreshCwIcon
              :size="16"
              class="home-banner__action-icon"
            />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="top">
          <div>{{ t('home.setNextBackground') }}</div>
          <div class="home-banner__tooltip-shortcut">
            {{ t('home.setPreviousBackground') }}
            <ContextMenuShortcut>{{ setPreviousBackgroundShortcutText }}</ContextMenuShortcut>
          </div>
        </TooltipContent>
      </Tooltip>

      <DropdownMenu
        :open="isDropdownOpen"
        @update:open="handleDropdownOpenChange"
      >
        <Tooltip>
          <TooltipTrigger as-child>
            <DropdownMenuTrigger as-child>
              <Button
                variant="ghost"
                size="icon"
                class="home-banner__action-button"
              >
                <SettingsIcon
                  :size="16"
                  class="home-banner__action-icon"
                />
              </Button>
            </DropdownMenuTrigger>
          </TooltipTrigger>
          <DropdownMenuContent
            side="bottom"
            align="start"
          >
            <DropdownMenuItem
              class="home-banner__menu-item"
              @click="isDropdownOpen = false; isMediaEditorOpen = true"
            >
              <ImageIcon :size="16" />
              <span>{{ t('home.backgroundManager') }}</span>
            </DropdownMenuItem>
            <Popover
              :open="isPositionPopoverOpen"
              :modal="false"
              @update:open="handlePositionPopoverOpenChange"
            >
              <PopoverTrigger as-child>
                <DropdownMenuItem
                  class="home-banner__menu-item"
                  @select.prevent
                >
                  <MoveIcon :size="16" />
                  <span>{{ t('home.customizeBanner') }}</span>
                </DropdownMenuItem>
              </PopoverTrigger>

              <PopoverContent
                side="right"
                align="start"
                :side-offset="8"
                class="home-banner__position-popover"
                @focus-outside="preventPopoverClose"
              >
                <div class="home-banner__position-controls">
                  <div class="home-banner__position-header">
                    <span class="home-banner__position-title">{{ t('home.customizeBanner') }}</span>
                    <Tooltip>
                      <TooltipTrigger as-child>
                        <Button
                          variant="ghost"
                          size="icon"
                          class="home-banner__position-reset"
                          @click="resetPosition"
                        >
                          <RotateCcwIcon :size="14" />
                        </Button>
                      </TooltipTrigger>
                      <TooltipContent side="top">
                        {{ t('home.resetBackgroundPosition') }}
                      </TooltipContent>
                    </Tooltip>
                  </div>

                  <div class="home-banner__layout-tiles">
                    <button
                      v-for="side in imageSides"
                      :key="side.value"
                      type="button"
                      class="home-banner__layout-tile"
                      :class="{ 'home-banner__layout-tile--active': layout.imageSide === side.value }"
                      :aria-pressed="layout.imageSide === side.value"
                      @click="setLayout('imageSide', side.value)"
                    >
                      <span
                        class="home-banner__layout-preview"
                        :class="`home-banner__layout-preview--${side.value}`"
                      />
                      <span class="home-banner__layout-caption">{{ t(side.labelKey) }}</span>
                    </button>
                  </div>

                  <div class="home-banner__position-switch">
                    <span class="home-banner__position-label">{{ t('home.bannerShowClock') }}</span>
                    <Switch
                      :model-value="layout.showClock"
                      @update:model-value="setLayout('showClock', $event)"
                    />
                  </div>

                  <div class="vela-label home-banner__section-title">
                    {{ t('home.bannerSize') }}
                  </div>

                  <div class="home-banner__position-slider-group">
                    <div class="home-banner__position-label">
                      {{ t('home.bannerHeight') }}: {{ layout.heightPx }}
                    </div>
                    <Slider
                      v-model="heightArray"
                      :min="200"
                      :max="480"
                      :step="10"
                    />
                  </div>

                  <div class="home-banner__position-slider-group">
                    <div class="home-banner__position-label">
                      {{ t('home.bannerWidth') }}: {{ layout.widthPercent }}%
                    </div>
                    <Slider
                      v-model="widthArray"
                      :min="40"
                      :max="100"
                      :step="1"
                    />
                  </div>

                  <template v-if="layout.imageSide !== 'none'">
                    <div class="vela-label home-banner__section-title">
                      {{ t('home.bannerImage') }}
                    </div>

                    <div class="home-banner__fit-options">
                      <Button
                        v-for="option in fitOptions"
                        :key="option.value"
                        :variant="layout.fit === option.value ? 'secondary' : 'ghost'"
                        size="sm"
                        :aria-pressed="layout.fit === option.value"
                        @click="setLayout('fit', option.value)"
                      >
                        {{ t(option.labelKey) }}
                      </Button>
                    </div>

                    <div class="home-banner__position-slider-group">
                      <div class="home-banner__position-label">
                        {{ t('home.bannerFade') }}: {{ layout.fadePercent }}%
                      </div>
                      <Slider
                        v-model="fadeArray"
                        :min="0"
                        :max="80"
                        :step="1"
                      />
                    </div>

                    <div
                      v-if="layout.imageSide !== 'full'"
                      class="home-banner__position-slider-group"
                    >
                      <div class="home-banner__position-label">
                        {{ t('home.bannerImageMaxWidth') }}: {{ layout.imageMaxWidthPercent }}%
                      </div>
                      <Slider
                        v-model="imageMaxWidthArray"
                        :min="20"
                        :max="100"
                        :step="1"
                      />
                    </div>

                    <div class="home-banner__position-slider-group">
                      <div class="home-banner__position-label">
                        {{ t('dialogs.homeBannerPositionDialog.positionXAxis') }}: {{ positionX }}%
                      </div>
                      <Slider
                        v-model="positionXArray"
                        :min="0"
                        :max="100"
                        :step="1"
                      />
                    </div>

                    <div class="home-banner__position-slider-group">
                      <div class="home-banner__position-label">
                        {{ t('dialogs.homeBannerPositionDialog.positionYAxis') }}: {{ positionY }}%
                      </div>
                      <Slider
                        v-model="positionYArray"
                        :min="0"
                        :max="100"
                        :step="1"
                      />
                    </div>

                    <div class="home-banner__position-slider-group">
                      <div class="home-banner__position-label">
                        {{ t('home.backgroundZoom') }}: {{ zoom }}%
                      </div>
                      <Slider
                        v-model="zoomArray"
                        :min="100"
                        :max="200"
                        :step="1"
                      />
                    </div>
                  </template>

                  <Button
                    variant="secondary"
                    size="sm"
                    class="home-banner__position-done"
                    @click="isPositionPopoverOpen = false"
                  >
                    {{ t('done') }}
                  </Button>
                </div>
              </PopoverContent>
            </Popover>
          </DropdownMenuContent>
          <TooltipContent side="top">
            {{ t('home.mediaBannerOptions') }}
          </TooltipContent>
        </Tooltip>
      </DropdownMenu>
    </div>

    <BackgroundManagerDialog
      v-if="isMediaEditorOpen"
      v-model:open="isMediaEditorOpen"
    />
  </div>
</template>

<style>
.home-banner {
  position: relative;
  overflow: hidden;
  flex: none;
  border-radius: var(--vela-r-tile);
  margin: var(--vela-space-5) var(--vela-space-5) 0;
  background-color: var(--vela-bg);
  background-image: radial-gradient(circle, var(--vela-s3) var(--vela-grid-dot), transparent calc(1.5 * var(--vela-grid-dot)));
  background-size: var(--vela-grid-step) var(--vela-grid-step);
}

/* The banner artwork sits on the right, the clock on the dot grid at the left */
.home-banner__media-container {
  position: absolute;
  overflow: hidden;
  width: 45%;
  height: 100%;
  inset-inline-end: 0;
}

/* Width follows the media aspect ratio, up to the max. image width of the layout */
.home-banner__media-container--fit {
  width: auto;
}

.home-banner--image-left .home-banner__media-container {
  inset-inline-end: auto;
  inset-inline-start: 0;
}

.home-banner--image-full .home-banner__media-container {
  width: 100%;
}

/* With the image on the left, clock and buttons move to the right */
.home-banner--image-left .home-banner__clock {
  align-items: flex-end;
  inset-inline-end: var(--vela-banner-inset);
  inset-inline-start: auto;
}

.home-banner--image-left .home-banner__actions {
  inset-inline-end: var(--vela-space-7);
  inset-inline-start: auto;
}

.home-banner__media {
  width: 100%;
  height: 100%;
  object-fit: cover;
  pointer-events: none;
  transition: opacity var(--vela-dur-slow) var(--vela-ease);
}

.home-banner__clock {
  position: absolute;
  z-index: 2;
  top: var(--vela-banner-inset);
  display: flex;
  flex-direction: column;
  gap: var(--vela-pad-panel);
  inset-inline-start: var(--vela-banner-inset);
}

.home-banner__clock .home-banner__time {
  color: var(--vela-fg);
  font-size: var(--vela-dot-lg);
}

.home-banner__greeting {
  color: var(--vela-fg);
  font-size: var(--vela-text-2xl);
  font-weight: 300;
}

.home-banner__actions {
  position: absolute;
  z-index: 3;
  bottom: var(--vela-space-5);
  display: flex;
  align-items: center;
  gap: var(--vela-space-2);
  inset-inline-start: var(--vela-space-7);
}

.home-banner__action-button {
  width: var(--vela-control);
  height: var(--vela-control);
  color: var(--vela-grey);
}

.home-banner__action-icon {
  stroke-width: var(--vela-icon-stroke);
}

.home-banner__tooltip-shortcut {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: var(--vela-space-2);
  color: hsl(var(--muted-foreground));
  font-size: var(--vela-text-sm);
  gap: var(--vela-space-5);
}

.home-banner__menu-item {
  display: flex;
  align-items: center;
  gap: var(--vela-space-4);
}

.home-banner__position-popover {
  overflow-y: auto;
  width: 280px;
  max-height: var(--reka-popover-content-available-height);
}

.home-banner__layout-tiles {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: var(--vela-space-3);
}

.home-banner__layout-tile {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--vela-space-2);
  color: var(--vela-grey);
  font-size: var(--vela-text-xs);
}

.home-banner__layout-tile:focus-visible {
  outline: 1px solid var(--vela-fg);
  outline-offset: 2px;
}

.home-banner__layout-preview {
  position: relative;
  overflow: hidden;
  width: 100%;
  height: 34px;
  border: 1px solid var(--vela-line);
  border-radius: var(--vela-r-tile);
  background-color: var(--vela-bg);
  background-image: radial-gradient(circle, var(--vela-s3) 0.7px, transparent 1px);
  background-size: 5px 5px;
}

.home-banner__layout-tile--active {
  color: var(--vela-fg);
}

.home-banner__layout-tile--active .home-banner__layout-preview {
  border-color: var(--vela-accent);
}

/* The image part of each preview */
.home-banner__layout-preview::after {
  position: absolute;
  top: 0;
  bottom: 0;
  background: var(--vela-grey);
  content: '';
}

.home-banner__layout-preview--right::after {
  width: 40%;
  inset-inline-end: 0;
}

.home-banner__layout-preview--left::after {
  width: 40%;
  inset-inline-start: 0;
}

.home-banner__layout-preview--full::after {
  width: 100%;
  inset-inline-start: 0;
}

.home-banner__layout-preview--none::after {
  content: none;
}

.home-banner__position-switch {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-4);
}

.home-banner__section-title {
  margin-bottom: calc(-1 * var(--vela-space-3));
}

.home-banner__fit-options {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--vela-space-2);
}

.home-banner__position-controls {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-6);
}

.home-banner__position-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.home-banner__position-title {
  font-size: var(--vela-text-md);
  font-weight: 500;
}

.home-banner__position-reset {
  width: var(--vela-control-sm);
  height: var(--vela-control-sm);
}

.home-banner__position-slider-group {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-4);
}

.home-banner__position-label {
  color: hsl(var(--muted-foreground));
  font-size: var(--vela-text-sm);
}

.home-banner__position-done {
  margin-top: var(--vela-space-2);
}
</style>
