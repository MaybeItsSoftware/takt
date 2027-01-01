import preact from '@preact/preset-vite';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [preact()],
  // Tells two open tabs apart when one is running an older build: only one
  // of them holds the workspace, and it must be the newer (worker/index.ts).
  define: { __BUILT_AT__: JSON.stringify(Date.now()) },
  // The fonts every client bundles live in shared/.
  server: { port: 5173, strictPort: true, fs: { allow: ['..'] } },
  preview: { port: 5173, strictPort: true },
  worker: { format: 'es' },
  build: { target: 'es2022', assetsInlineLimit: 0 },
  test: { include: ['tests/**/*.test.ts'] },
});
