import { readFileSync } from 'node:fs';
import preact from '@preact/preset-vite';
import type { Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

// The dev stack allows 5173 to 5178, for checkouts worked on side by side.
const port = Number(process.env.TAKT_WEB_PORT ?? 5173);

/** Writes the service worker, knowing every file it has to keep. What is only
 * fetched when asked for (licences, the other fonts) is kept once it is. */
function offline(): Plugin {
  return {
    name: 'takt-offline',
    apply: 'build',
    generateBundle(_, bundle) {
      const files = Object.keys(bundle).filter(
        (file) =>
          /\.(js|css|wasm)$|(IBMPlexSans|Lilex)[^/]*\.ttf$/.test(file) &&
          !/LICENSE|license|OFL/.test(file),
      );
      const kept = ['/', '/icon.svg', '/icon-512.png', '/manifest.webmanifest', '/theme.js'];
      const source = readFileSync(new URL('src/offline.js', import.meta.url), 'utf8')
        .replace('__BUILD__', String(Date.now()))
        .replace('__FILES__', JSON.stringify([...kept, ...files.map((file) => `/${file}`)]));
      this.emitFile({ type: 'asset', fileName: 'sw.js', source });
    },
  };
}

export default defineConfig({
  plugins: [preact(), offline()],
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
