import preact from '@preact/preset-vite';
import { defineConfig } from 'vitest/config';

// The dev stack allows 5173 to 5178, for checkouts worked on side by side.
const port = Number(process.env.TAKT_WEB_PORT ?? 5173);

export default defineConfig({
  plugins: [preact()],
  // Tells two open tabs apart when one is running an older build: only one
  // of them holds the workspace, and it must be the newer (worker/index.ts).
  define: { __BUILT_AT__: JSON.stringify(Date.now()) },
  // The fonts every client bundles live in shared/.
  server: { port, strictPort: true, fs: { allow: ['..'] } },
  preview: { port, strictPort: true },
  worker: { format: 'es' },
  build: { target: 'es2022', assetsInlineLimit: 0 },
  test: { include: ['tests/**/*.test.ts'] },
});
