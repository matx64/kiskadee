const OFFLINE = "/offline";

async function install() {
  const cache = await caches.open("kiskadee");
  await cache.add(new Request(OFFLINE, { cache: "reload" }));
  await self.skipWaiting();
}

self.addEventListener("install", (event) => event.waitUntil(install()));

self.addEventListener("fetch", (event) => {
  if (event.request.mode === "navigate") {
    event.respondWith(fetch(event.request).catch(() => caches.match(OFFLINE)));
  }
});
