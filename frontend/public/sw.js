// Replace legacy Vite/Workbox /sw.js registrations, purge stale browser caches,
// and keep Web Push notifications working via /push-sw.js.
importScripts("/push-sw.js");

self.addEventListener("install", () => {
    self.skipWaiting();
});

self.addEventListener("activate", (event) => {
    event.waitUntil(
        (async () => {
            if (typeof caches !== "undefined") {
                const keys = await caches.keys();
                await Promise.all(keys.map((key) => caches.delete(key)));
            }
            await self.clients.claim();
        })(),
    );
});
