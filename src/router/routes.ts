// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import HomePage from '@/modules/home/pages/home.vue';
import type { RouteRecordRaw } from 'vue-router';

export function loadNavigatorRoute() {
  return import('@/modules/navigator/pages/navigator.vue');
}

export const quickViewRoute: RouteRecordRaw = {
  path: '/quick-view',
  name: 'quick-view',
  component: () => import('@/modules/quick-view/pages/quick-view.vue'),
  meta: { layout: 'quick-view' },
};

export const printViewRoute: RouteRecordRaw = {
  path: '/print-view',
  name: 'print-view',
  component: () => import('@/modules/print-view/pages/print-view.vue'),
  meta: { layout: 'quick-view' },
};

export const fileDialogRoute: RouteRecordRaw = {
  path: '/file-dialog',
  name: 'file-dialog',
  component: () => import('@/modules/file-dialog/pages/file-dialog.vue'),
  meta: { layout: 'file-dialog' },
};

export const trashRoute: RouteRecordRaw = {
  path: '/trash',
  name: 'trash',
  component: () => import('@/modules/trash/pages/trash.vue'),
};

export const routes: RouteRecordRaw[] = [
  {
    path: '/',
    name: 'home',
    component: HomePage,
  },
  {
    path: '/gallery',
    name: 'gallery',
    component: () => import('@/modules/gallery/pages/gallery.vue'),
  },
  {
    path: '/navigator',
    name: 'navigator',
    component: loadNavigatorRoute,
  },
  {
    path: '/dashboard',
    name: 'dashboard',
    component: () => import('@/modules/dashboard/pages/dashboard.vue'),
  },
  {
    path: '/settings',
    name: 'settings',
    component: () => import('@/modules/settings/pages/settings.vue'),
  },
];
