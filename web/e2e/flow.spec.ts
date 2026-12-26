import { createServer, type Server } from 'node:http';
import { expect, test } from '@playwright/test';

function silentWav(seconds: number, sampleRate = 8000): Buffer {
	const dataLength = seconds * sampleRate * 2;
	const buffer = Buffer.alloc(44 + dataLength);
	buffer.write('RIFF', 0);
	buffer.writeUInt32LE(36 + dataLength, 4);
	buffer.write('WAVE', 8);
	buffer.write('fmt ', 12);
	buffer.writeUInt32LE(16, 16);
	buffer.writeUInt16LE(1, 20);
	buffer.writeUInt16LE(1, 22);
	buffer.writeUInt32LE(sampleRate, 24);
	buffer.writeUInt32LE(sampleRate * 2, 28);
	buffer.writeUInt16LE(2, 32);
	buffer.writeUInt16LE(16, 34);
	buffer.write('data', 36);
	buffer.writeUInt32LE(dataLength, 40);
	return buffer;
}

async function startFeedServer(): Promise<{ server: Server; feedUrl: string; audioUrl: string }> {
	const wav = silentWav(20);
	const server = createServer((request, response) => {
		const url = request.url ?? '/';
		if (url.startsWith('/audio.wav')) {
			response.writeHead(200, {
				'Content-Type': 'audio/wav',
				'Content-Length': String(wav.length),
				'Accept-Ranges': 'bytes'
			});
			response.end(wav);
			return;
		}
		if (url.startsWith('/feed.xml')) {
			const address = server.address();
			const port = typeof address === 'object' && address ? address.port : 0;
			const feed = `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>E2E Radio</title>
    <description>End-to-end test podcast</description>
    <item>
      <guid>e2e-episode-1</guid>
      <title>E2E Episode</title>
      <description>Episode used by the Playwright flow</description>
      <pubDate>Mon, 01 Jan 2024 00:00:00 GMT</pubDate>
      <enclosure url="http://127.0.0.1:${port}/audio.wav" length="${wav.length}" type="audio/wav" />
    </item>
  </channel>
</rss>`;
			response.writeHead(200, {
				'Content-Type': 'application/rss+xml',
				'Content-Length': String(Buffer.byteLength(feed))
			});
			response.end(feed);
			return;
		}
		response.writeHead(404);
		response.end('not found');
	});
	await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
	const address = server.address();
	const port = typeof address === 'object' && address ? address.port : 0;
	return {
		server,
		feedUrl: `http://127.0.0.1:${port}/feed.xml`,
		audioUrl: `http://127.0.0.1:${port}/audio.wav`
	};
}

let feed: { server: Server; feedUrl: string; audioUrl: string };

test.beforeAll(async () => {
	feed = await startFeedServer();
});

test.afterAll(() => {
	feed.server.close();
});

test('setup, RSS subscribe, playback and position restore', async ({ page }) => {
	await page.addInitScript(() => {
		try {
			localStorage.setItem('mion-locale', 'en');
		} catch {
			// ignore
		}
	});

	await page.goto('/');
	await expect(page.getByRole('heading', { name: 'Initial setup' })).toBeVisible();
	await page.getByLabel('Name').fill('Admin');
	await page.getByLabel('Email').fill('admin@example.com');
	await page.getByLabel('Password').fill('StrongPassword123!');
	await page.getByRole('button', { name: 'Create admin account' }).click();

	await expect(page.getByRole('heading', { name: 'Recent episodes' })).toBeVisible();

	await page.goto('/discover');
	await page.getByRole('tab', { name: 'RSS URL' }).click();
	await page.getByPlaceholder('https://example.com/feed.xml').fill(feed.feedUrl);
	const subscribed = page.waitForResponse(
		(response) =>
			response.url().endsWith('/api/v1/podcasts') && response.request().method() === 'POST'
	);
	await page.getByRole('button', { name: 'Subscribe' }).click();
	expect((await subscribed).status()).toBe(201);

	await page.goto('/podcasts');
	await page.getByRole('link', { name: /E2E Radio/ }).first().click();
	await expect(page.getByText('E2E Episode').first()).toBeVisible();
	await page.getByRole('link', { name: /E2E Episode/ }).first().click();

	await expect(page.getByRole('heading', { name: 'E2E Episode' })).toBeVisible();
	await page.getByRole('button', { name: 'Play' }).first().click();
	const footer = page.locator('footer');
	await expect(footer.getByText('E2E Episode')).toBeVisible();
	await page.waitForTimeout(1500);
	await footer.getByRole('button', { name: 'Pause' }).click();

	const saved = await page.evaluate(() => {
		const raw = localStorage.getItem('mion-last-played');
		return raw ? JSON.parse(raw) : null;
	});
	expect(saved).not.toBeNull();
	expect(saved.position).toBeGreaterThan(0.5);

	// The progress update is queued to the backend after pausing.
	let progressSaved = false;
	for (let attempt = 0; attempt < 15; attempt += 1) {
		const res = await page.request.get('http://127.0.0.1:8123/api/v1/episodes?limit=1');
		if (res.ok()) {
			const episodes = (await res.json()) as { position_seconds?: number }[];
			if ((episodes[0]?.position_seconds ?? 0) > 0) {
				progressSaved = true;
				break;
			}
		}
		await page.waitForTimeout(500);
	}
	expect(progressSaved).toBe(true);

	await page.reload();
	await expect(page.locator('footer').getByText('E2E Episode')).toBeVisible();
});

test('onboarding, notifications UI, settings, playlists, mobile markers and deep link', async ({ page }) => {
	await page.addInitScript(() => {
		try {
			localStorage.setItem('mion-locale', 'en');
		} catch {
			// ignore
		}
	});
	await page.goto('/');
	await page.getByLabel('Email').fill('admin@example.com');
	await page.getByLabel('Password').fill('StrongPassword123!');
	await page.getByRole('button', { name: 'Sign in', exact: true }).click();
	await expect(page.getByRole('heading', { name: 'Recent episodes' })).toBeVisible();
	await expect(page.getByRole('heading', { name: 'Get started' })).toBeVisible();

	// Notification clicks target episodes/{id}?play=1 and load the episode into the player.
	const episodeResponse = await page.request.get('http://127.0.0.1:8123/api/v1/episodes?limit=1');
	const episodes = (await episodeResponse.json()) as { id: number }[];
	expect(episodes.length).toBeGreaterThan(0);
	const episodeId = episodes[0].id;
	await page.goto(`/episodes/${episodeId}?play=1`);
	await expect(page.locator('footer').getByText('E2E Episode')).toBeVisible();

	// Notification preferences and empty history are available before subscribing.
	await page.goto('/settings?section=notifications');
	await expect(
		page.locator('nav').getByRole('button', { name: 'Notifications' })
	).toHaveAttribute('aria-current', 'page');
	await expect(page.getByText('Notification sources')).toBeVisible();
	await expect(page.getByText('No notifications yet')).toBeVisible();
	const followedHosts = page.getByRole('switch', { name: 'Followed hosts' });
	await expect(followedHosts).toHaveAttribute('aria-checked', 'true');
	const preferencesPatched = page.waitForResponse(
		(response) =>
			response.url().endsWith('/api/v1/push/preferences') &&
			response.request().method() === 'PATCH'
	);
	await followedHosts.click();
	const patchedResponse = await preferencesPatched;
	expect(patchedResponse.ok()).toBe(true);
	expect(await patchedResponse.json()).toMatchObject({ followed_hosts: false });
	await expect(page.getByText('Notification preferences saved')).toBeVisible();

	// A test notification is recorded in history and shown after reloading settings.
	await page.evaluate(async () => {
		await fetch('/api/v1/push/test', { method: 'POST' });
	});
	await page.reload();
	await expect(page.getByText('Test notification')).toBeVisible();
	await expect(page.getByRole('switch', { name: 'Followed hosts' })).toHaveAttribute(
		'aria-checked',
		'false'
	);

	// Settings search, automation settings, save and reload persistence.
	await page.getByPlaceholder('Search settings…').fill('webhook');
	const result = page.getByRole('button', { name: /Automation & integrations.*webhook/i });
	await expect(result).toBeVisible();
	await result.click();
	await expect(page.getByRole('heading', { name: 'Automation & integrations' })).toBeVisible();

	const maintenance = page
		.locator('[data-slot="card"]', { hasText: 'Feed refresh, auto-download & cleanup' })
		.first();
	await maintenance.locator('input[type="number"]').first().fill('30');
	const saved = page.waitForResponse(
		(response) =>
			response.url().endsWith('/api/v1/settings/server') &&
			response.request().method() === 'PATCH'
	);
	await page.getByRole('button', { name: 'Save' }).click();
	expect((await saved).status()).toBe(200);
	await expect(page.getByText(/Saved/).first()).toBeVisible();

	await page.goto('/settings?section=automation');
	await expect(page.getByRole('heading', { name: 'Automation & integrations' })).toBeVisible();
	await expect(
		page
			.locator('[data-slot="card"]', { hasText: 'Feed refresh, auto-download & cleanup' })
			.first()
			.locator('input[type="number"]')
			.first()
	).toHaveValue('30');

	// Bookmarks, playlist creation from a bookmark, and mobile seek-bar bookmark markers.
	await page.goto('/bookmarks');
	await expect(page.getByText('No bookmarks yet')).toBeVisible();
	const bookmarkStatus = await page.evaluate(async (id) => {
		const response = await fetch(`/api/v1/episodes/${id}/bookmarks`, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: JSON.stringify({ position_seconds: 12, note: 'E2E bookmark' })
		});
		return response.status;
	}, episodeId);
	expect(bookmarkStatus).toBeLessThan(400);

	await page.reload();
	await expect(page.getByText('E2E bookmark').first()).toBeVisible();
	await page.getByRole('button', { name: 'Add to playlist' }).first().click();
	await page.getByRole('menuitem', { name: 'New playlist' }).click();
	const dialog = page.getByRole('dialog');
	await dialog.getByPlaceholder('New playlist name').fill('E2E Playlist');
	const playlistCreated = page.waitForResponse(
		(response) =>
			response.url().endsWith('/api/v1/playlists') && response.request().method() === 'POST'
	);
	const playlistItemAdded = page.waitForResponse(
		(response) =>
			/\/api\/v1\/playlists\/\d+\/items$/.test(response.url()) &&
			response.request().method() === 'POST'
	);
	await dialog.getByRole('button', { name: 'Create' }).click();
	expect((await playlistCreated).ok()).toBe(true);
	expect((await playlistItemAdded).ok()).toBe(true);
	await page.goto('/playlists');
	await expect(page.getByText('E2E Playlist').first()).toBeVisible();

	await page.setViewportSize({ width: 390, height: 844 });
	await page.goto(`/episodes/${episodeId}?play=1`);
	await expect(page.locator('footer').getByText('E2E Episode')).toBeVisible();
	const mobileBookmark = page.getByRole('button', { name: 'Play from here 0:12' });
	await expect(mobileBookmark).toBeVisible();
	await mobileBookmark.click();

	// Followed-host feed section is present on the hosts page.
	await page.goto('/hosts');
	await expect(page.getByRole('heading', { name: 'New episodes from followed hosts' })).toBeVisible();

	// The built service worker registers and activates so push/click handlers are wired.
	const serviceWorkerActive = await page.evaluate(async () => {
		if (!('serviceWorker' in navigator)) return false;
		const registration = await navigator.serviceWorker.ready;
		return Boolean(registration.active);
	});
	expect(serviceWorkerActive).toBe(true);
});

test('sidebar rail, mobile nav, landscape player and YouTube backfill', async ({ page }) => {
	await page.addInitScript(() => {
		try {
			localStorage.setItem('mion-locale', 'en');
		} catch {
			// ignore
		}
	});
	await page.goto('/');
	await page.getByLabel('Email').fill('admin@example.com');
	await page.getByLabel('Password').fill('StrongPassword123!');
	await page.getByRole('button', { name: 'Sign in', exact: true }).click();
	await expect(page.getByRole('heading', { name: 'Recent episodes' })).toBeVisible();

	// Desktop sidebar collapses and persists the state.
	await page.getByRole('button', { name: 'Collapse sidebar' }).click();
	await expect(page.getByRole('button', { name: 'Expand sidebar' })).toBeVisible();
	expect(await page.evaluate(() => localStorage.getItem('mion-sidebar-collapsed'))).toBe('1');
	await page.reload();
	await expect(page.getByRole('button', { name: 'Expand sidebar' })).toBeVisible();
	await page.getByRole('button', { name: 'Expand sidebar' }).click();
	await expect(page.getByRole('button', { name: 'Collapse sidebar' })).toBeVisible();

	// YouTube backfill button is shown on YouTube podcasts and reports results.
	const created = await page.request.post('http://127.0.0.1:8123/api/v1/podcasts', {
		data: { rss_url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ' }
	});
	expect(created.status()).toBe(201);
	const podcast = (await created.json()) as { id: number };
	await page.route('**/api/v1/podcasts/*/youtube/backfill*', (route) =>
		route.fulfill({
			status: 200,
			contentType: 'application/json',
			body: JSON.stringify({ podcast_id: podcast.id, fetched: 2, added: 1 })
		})
	);
	await page.goto(`/podcasts/${podcast.id}`);
	await page.getByRole('tab', { name: 'Settings' }).click();
	const backfill = page.getByRole('button', { name: 'Import history' });
	await expect(backfill).toBeVisible();
	await backfill.click();
	await expect(page.getByText('YouTube history checked (2 / 1)')).toBeVisible();

	// Mobile bottom navigation appears on narrow screens.
	await page.setViewportSize({ width: 390, height: 844 });
	const mobileNav = page.locator('.mobile-bottom-nav');
	await expect(mobileNav).toBeVisible();
	await expect(mobileNav.getByRole('link', { name: 'Home' })).toBeVisible();
	await expect(mobileNav.getByRole('link', { name: 'Queue' })).toBeVisible();

	// Landscape phone expands Now Playing into a two-column layout.
	const episodeResponse = await page.request.get('http://127.0.0.1:8123/api/v1/episodes?limit=20');
	const episodes = (await episodeResponse.json()) as { id: number; title: string }[];
	const e2eEpisode = episodes.find((episode) => episode.title === 'E2E Episode');
	expect(e2eEpisode).toBeDefined();
	await page.setViewportSize({ width: 844, height: 390 });
	await page.goto(`/episodes/${e2eEpisode!.id}?play=1`);
	await expect(page.locator('footer').getByText('E2E Episode')).toBeVisible();
	await page.locator('footer button[aria-label="Expand player"]').first().click();
	const grid = page.locator('.player-sheet-grid');
	await expect(grid).toBeVisible();
	const columns = await grid.evaluate((element) => getComputedStyle(element).gridTemplateColumns);
	expect(columns.trim().split(/\s+/).length).toBe(2);
});
