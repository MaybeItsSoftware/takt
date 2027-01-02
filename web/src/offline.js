// The service worker: keeps the page itself, so Takt opens without a
// connection (the tasks are in the browser already). vite.config.ts writes
// the two constants in as it builds. Nothing from the servers is ever kept.

const BUILD = '__BUILD__';
const FILES = __FILES__;
const PREFIX = 'takt-page-';
const NAME = PREFIX + BUILD;
/** How long the network has before the kept page is shown instead. */
const PATIENCE = 4000;

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(NAME)
      .then((cache) => cache.addAll(FILES.map((file) => new Request(file, { cache: 'reload' }))))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const names = (await caches.keys()).filter((name) => name.startsWith(PREFIX));
      // The one before stays: a tab still on it may yet ask for more of it.
      const old = names.filter((name) => name !== NAME).slice(0, -1);
      await Promise.all(old.map((name) => caches.delete(name)));
      await self.clients.claim();
    })(),
  );
});

async function page(request) {
  const kept = () => caches.open(NAME).then((cache) => cache.match('/'));
  try {
    const answer = await fetch(request, { signal: AbortSignal.timeout(PATIENCE) });
    // A captive portal or a server in trouble isn't the page.
    if (answer.ok || answer.type === 'opaqueredirect') return answer;
    return (await kept()) ?? answer;
  } catch (error) {
    const page = await kept();
    if (page) return page;
    throw error;
  }
}

/** Named by what is in it, so once kept it never goes stale. */
async function asset(request) {
  const now = await caches.open(NAME);
  const kept =
    (await now.match(request, { ignoreVary: true })) ??
    (await caches.match(request, { ignoreVary: true }));
  if (kept) return kept;
  const answer = await fetch(request);
  if (answer.ok) await now.put(request, answer.clone());
  return answer;
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== self.location.origin) return;
  if (request.mode === 'navigate') event.respondWith(page(request));
  else if (url.pathname.startsWith('/assets/') || FILES.includes(url.pathname)) {
    event.respondWith(asset(request));
  }
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  event.waitUntil(
    self.clients
      .matchAll({ type: 'window' })
      .then((open) => (open[0] ? open[0].focus() : self.clients.openWindow('/today'))),
  );
});
