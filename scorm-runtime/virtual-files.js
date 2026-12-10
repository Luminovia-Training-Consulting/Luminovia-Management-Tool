/* global self, URL, MessageChannel, Response, Headers */
/** Serve archive files from the live launcher at a private per-launch origin. */
const prefix = "/scorm/session/";

self.addEventListener("install", (event) =>
  event.waitUntil(self.skipWaiting()),
);
self.addEventListener("activate", (event) =>
  event.waitUntil(self.clients.claim()),
);
self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin || !url.pathname.startsWith(prefix))
    return;

  event.respondWith(
    (async () => {
      if (!["GET", "HEAD"].includes(event.request.method))
        return new Response(null, { status: 405 });
      const clients = await self.clients.matchAll({ type: "window" });
      const launcher = clients.find(
        ({ url: address }) => new URL(address).pathname === "/launch",
      );
      if (!launcher) return new Response(null, { status: 404 });

      const head = event.request.method === "HEAD";
      const range = event.request.headers.get("range");
      const transfer = new MessageChannel();
      const asset = await new Promise((resolve) => {
        const timer = self.setTimeout(() => resolve(null), 2000);
        transfer.port1.onmessage = ({ data }) => {
          self.clearTimeout(timer);
          resolve(data);
        };
        launcher.postMessage(
          {
            path: url.pathname.slice(prefix.length),
            head,
            acceptsBlob: range !== null,
          },
          [transfer.port2],
        );
      });
      transfer.port1.close();
      if (!asset) return new Response(null, { status: 404 });

      const size = asset.bytes?.byteLength ?? asset.bytes?.size ?? asset.size;
      const headers = new Headers({
        "Content-Type": asset.type,
        "Content-Security-Policy": asset.policy,
        "X-Content-Type-Options": "nosniff",
        "Cache-Control": "no-store",
        "Content-Length": String(size),
        "Referrer-Policy": "no-referrer",
        "Accept-Ranges": "bytes",
      });
      if (head) return new Response(null, { headers });
      if (range === null) return new Response(asset.bytes, { headers });
      const bounds = /^bytes=(\d{0,12})-(\d{0,12})$/i.exec(range);
      let start = size;
      let end = size - 1;
      if (bounds?.[1]) {
        start = Number(bounds[1]);
        if (bounds[2]) end = Math.min(Number(bounds[2]), end);
      } else if (Number(bounds?.[2]) > 0) {
        start = Math.max(0, size - Number(bounds[2]));
      }
      if (start > end) {
        headers.set("Content-Range", `bytes */${size}`);
        headers.set("Content-Length", "0");
        return new Response(null, { status: 416, headers });
      }
      headers.set("Content-Range", `bytes ${start}-${end}/${size}`);
      headers.set("Content-Length", String(end - start + 1));
      return new Response(asset.bytes.slice(start, end + 1), {
        status: 206,
        headers,
      });
    })(),
  );
});
