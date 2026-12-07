// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { type VariantProps, cva } from 'class-variance-authority';

export { default as Button } from './button.vue';
export { default as ConfirmButton } from './confirm-button.vue';

export const buttonVariants = cva(
  'vela-ui-button',
  {
    variants: {
      variant: {
        default: 'vela-ui-button--default',
        destructive: 'vela-ui-button--destructive',
        outline: 'vela-ui-button--outline',
        secondary: 'vela-ui-button--secondary',
        tertiary: 'vela-ui-button--tertiary',
        ghost: 'vela-ui-button--ghost',
        link: 'vela-ui-button--link',
      },
      size: {
        default: 'vela-ui-button--size-default',
        xs: 'vela-ui-button--size-xs',
        sm: 'vela-ui-button--size-sm',
        lg: 'vela-ui-button--size-lg',
        icon: 'vela-ui-button--size-icon',
      },
    },
    defaultVariants: {
      variant: 'default',
      size: 'default',
    },
  },
);

export type ButtonVariants = VariantProps<typeof buttonVariants>;
