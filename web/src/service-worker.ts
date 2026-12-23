/// <reference types="@sveltejs/kit" />
/// <reference no-default-lib="true"/>
/// <reference lib="esnext" />
/// <reference lib="webworker" />

import { build, files, version } from '$service-worker';
import { withBase } from './lib/api/base';

const sw = self as unknown as ServiceWorkerGlobalScope;
const SHELL_CACHE = `mion-shell-${version}`;
const FONT_PATTERN = /\.(?:woff2?|ttf|otf)$/i;
const PRECACHE_ASSETS = [...build, ...files].filter((asset) => !FONT_PATTERN.test(asset));

sw.addEventListener('install', (event) => {
	event.waitUntil(
		caches
			.open(SHELL_CACHE)
			.then((cache) => cache.addAll(PRECACHE_ASSETS))
			.then(() => sw.skipWaiting())
	);
});

sw.addEventListener('activate', (event) => {
	event.waitUntil(
		caches
			.keys()
			.then((keys) =>
				Promise.all(
					keys
						.filter((key) => key.startsWith('mion-shell-') && key !== SHELL_CACHE)
						.map((key) => caches.delete(key))
				)
			)
			.then(() => sw.clients.claim())
	);
});

sw.addEventListener('fetch', (event) => {
	const { request } = event;
	if (request.method !== 'GET') return;

	const url = new URL(request.url);
	if (url.origin !== sw.location.origin) return;

	// Never cache API calls or streaming audio inside the shell cache.
	if (url.pathname.startsWith(withBase('/api/')) || url.pathname.startsWith(withBase('/media/'))) {
		return;
	}

	if (request.mode === 'navigate') {
		event.respondWith(
			fetch(request).catch(async () => {
				const cache = await caches.open(SHELL_CACHE);
				return (await cache.match(withBase('/'))) ?? Response.error();
			})
		);
		return;
	}

	event.respondWith(
		caches.match(request).then(async (cached) => {
			if (cached) return cached;
			const response = await fetch(request);
			if (response.ok && (FONT_PATTERN.test(url.pathname) || PRECACHE_ASSETS.includes(url.pathname))) {
				const cache = await caches.open(SHELL_CACHE);
				void cache.put(request, response.clone());
			}
			return response;
		})
	);
});

sw.addEventListener('push', (event) => {
	let payload: { title?: string; body?: string; url?: string } = {};
	try {
		payload = event.data?.json() ?? {};
	} catch {
		payload = { body: event.data?.text() ?? '' };
	}
	const title = payload.title || 'Mion';
	const icon = new URL('icon-192.png', sw.registration.scope).href;
	event.waitUntil(
		sw.registration.showNotification(title, {
			body: payload.body ?? '',
			icon,
			badge: icon,
			data: { url: payload.url ?? '' }
		})
	);
});

sw.addEventListener('notificationclick', (event) => {
	event.notification.close();
	const target = (event.notification.data as { url?: string } | null)?.url ?? '';
	const url = target ? new URL(target, sw.registration.scope).href : sw.registration.scope;
	event.waitUntil(
		(async () => {
			const windows = await sw.clients.matchAll({ type: 'window', includeUncontrolled: true });
			for (const client of windows) {
				if ('focus' in client) {
					await client.navigate(url);
					return client.focus();
				}
			}
			return sw.clients.openWindow(url);
		})()
	);
});
