import { availableParallelism } from 'node:os';
import { fileURLToPath } from 'node:url';
import { mergeConfig, defineConfig, configDefaults } from 'vitest/config';
import viteConfig from './vite.config';

// This test replaces window.location, which the window of a vmThreads context does not allow.
const replacesLocation = 'src/utils/__tests__/module-load-recovery.test.ts';

export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      environment: 'node',
      exclude: [...configDefaults.exclude, 'e2e/**', '.*/**'],
      root: fileURLToPath(new URL('./', import.meta.url)),
      // Runs every file in its own context of a few reused threads: half the time of a new process per file.
      // With only one worker Vitest shares the context between files, so few cores and --maxWorkers=1 need --pool=forks.
      pool: availableParallelism() > 3 ? 'vmThreads' : 'forks',
      // Replaces a thread before it gets too big. The default is above the heap limit of a thread.
      vmMemoryLimit: '1GB',
      projects: [
        {
          extends: true,
          test: {
            name: 'unit',
            exclude: [replacesLocation],
          },
        },
        {
          extends: true,
          test: {
            name: 'process',
            include: [replacesLocation],
            pool: 'forks',
          },
        },
      ],
    },
  }),
);
