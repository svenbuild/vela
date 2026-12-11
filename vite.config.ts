import { fileURLToPath, URL } from 'node:url';
import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import vueDevTools from 'vite-plugin-vue-devtools';
import { run } from 'vite-plugin-run';
import { rejectTestModulesInProductionBuild } from './src/build/reject-test-modules-in-production-build';
import { rekaPatches } from './src/build/reka-patches';

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig({
  plugins: [
    vue(),
    vueDevTools(),
    rejectTestModulesInProductionBuild(),
    rekaPatches(),
    {
      ...run([
        {
          name: 'Sync License Headers',
          run: ['npm', 'run', 'sync-license'],
          pattern: ['src/**/*.{vue,ts,js}', 'src-tauri/src/**/*.rs'],
        },
        {
          name: 'Sync i18n Files',
          run: ['npm', 'run', 'sync-i18n'],
          pattern: ['src/localization/messages/en.json'],
        },
      ]),
      // Dev server only: a build must not rewrite source files.
      apply: 'serve',
    },
  ],
  resolve: {
    alias: [
      // Every invoke goes through the diagnostics log wrapper (not in unit tests).
      ...(!process.env.VITEST
        ? [{
            find: /^@tauri-apps\/api\/core$/,
            replacement: fileURLToPath(new URL('./src/utils/diagnostics/tauri-core.ts', import.meta.url)),
          }]
        : []),
      {
        find: '@',
        replacement: fileURLToPath(new URL('./src', import.meta.url)),
      },
      {
        find: '@shared',
        replacement: fileURLToPath(new URL('./src-shared', import.meta.url)),
      },
    ],
  },
  envPrefix: ['VITE_', 'TAURI_ENV_*'],
  clearScreen: false, // Prevent vite from obscuring rust errors
  server: {
    port: 1420,
    strictPort: true,
    host: host || '127.0.0.1',
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ['**/src-tauri/target/**', '**/node_modules/**'],
    },
  },
  build: {
    reportCompressedSize: false,
    rollupOptions: {
      onwarn(warning, defaultHandler) {
        if (
          typeof warning.message === 'string'
          && warning.message.includes('dynamically imported')
          && warning.message.includes('dynamic import will not move module into another chunk')
        ) {
          return;
        }

        defaultHandler(warning);
      },
    },
    target:
      process.env.TAURI_ENV_PLATFORM == 'windows'
        ? 'chrome138'
        : 'safari17',
    minify: !process.env.TAURI_ENV_DEBUG ? 'esbuild' : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});
