import { createServer, type Server } from 'node:http';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium, expect, test, type BrowserContext, type Page } from '@playwright/test';

const ORIGIN = 'http://127.0.0.1:8123';

interface DynamicFeed {
	server: Server;
	feedUrl: string;
	addEpisode: () => void;
}

async function startDynamicFeed(): Promise<DynamicFeed> {
	let extra = 0;
	const server = createServer((request, response) => {
		if (!request.url?.startsWith('/feed.xml')) {
			response.writeHead(404);
			response.end('not found');
			return;
		}
		const items = [
			'<item><guid>real-push-1</guid><title>Real Push Episode One</title><enclosure url="http://127.0.0.1/ep1.mp3" length="10" type="audio/mpeg" /></item>',
			'<item><guid>real-push-2</guid><title>Real Push Episode Two</title><enclosure url="http://127.0.0.1/ep2.mp3" length="10" type="audio/mpeg" /></item>'
		];
		for (let index = 3; index < 3 + extra; index += 1) {
			items.push(
				`<item><guid>real-push-${index}</guid><title>Real Push Episode ${index}</title><enclosure url="http://127.0.0.1/ep${index}.mp3" length="10" type="audio/mpeg" /></item>`
			);
		}
		const xml = `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Real Push Show</title>${items.join('')}</channel></rss>`;
		response.writeHead(200, { 'Content-Type': 'application/rss+xml' });
		response.end(xml);
	});
	const listening = Promise.withResolvers<void>();
	server.listen(0, '127.0.0.1', () => listening.resolve());
	await listening.promise;
	const address = server.address();
	const port = typeof address === 'object' && address ? address.port : 0;
	return {
		server,
		feedUrl: `http://127.0.0.1:${port}/feed.xml`,
		addEpisode: () => {
			extra += 1;
		}
	};
}

interface BrowserNotification {
	title: string;
	body: string;
	data: unknown;
}

async function createOrSignIn(page: Page): Promise<void> {
	await page.goto(ORIGIN + '/');
	const setupHeading = page.getByRole('heading', { name: 'Initial setup' });
	const loginHeading = page.getByRole('heading', { name: 'Sign in' });
	await expect(setupHeading.or(loginHeading)).toBeVisible();
	if (await setupHeading.isVisible()) {
		await page.getByLabel('Name').fill('Admin');
		await page.getByLabel('Email').fill('admin@example.com');
		await page.getByLabel('Password').fill('StrongPassword123!');
		await page.getByRole('button', { name: 'Create admin account' }).click();
	} else {
		await page.getByLabel('Email').fill('admin@example.com');
		await page.getByLabel('Password').fill('StrongPassword123!');
		await page.getByRole('button', { name: 'Sign in', exact: true }).click();
	}
	await expect(page.getByRole('heading', { name: 'Recent episodes' })).toBeVisible();
}

test('delivers a real Web Push notification to a browser subscription', async () => {
	test.skip(
		process.env.MION_E2E_REAL_PUSH !== '1',
		'Set MION_E2E_REAL_PUSH=1 to run real FCM push delivery (requires Chrome and outbound network)'
	);
	test.setTimeout(150_000);

	const feed = await startDynamicFeed();
	const userDataDir = mkdtempSync(join(tmpdir(), 'mion-real-push-'));
	let context: BrowserContext | undefined;
	try {
		context = await chromium.launchPersistentContext(userDataDir, {
			channel: 'chrome',
			headless: true,
			permissions: ['notifications']
		});
		await context.grantPermissions(['notifications'], { origin: ORIGIN });
		await context.addInitScript(() => {
			try {
				localStorage.setItem('mion-locale', 'en');
			} catch {
				// ignore
			}
		});
		const page = context.pages()[0] ?? (await context.newPage());
		await createOrSignIn(page);

		const podcast = await page.evaluate<{ status: number; id: number | null }>(
			async (rssUrl) => {
				const response = await fetch('/api/v1/podcasts', {
					method: 'POST',
					headers: { 'Content-Type': 'application/json' },
					body: JSON.stringify({ rss_url: rssUrl })
				});
				const body: unknown = await response.json().catch(() => null);
				const id =
					body && typeof body === 'object' && 'id' in body && typeof body.id === 'number'
						? body.id
						: null;
				return { status: response.status, id };
			},
			feed.feedUrl
		);
		expect(podcast.status).toBe(201);
		if (podcast.id === null) throw new Error('Podcast id was not returned');

		// Enable push through the real settings UI (creates a real browser subscription).
		await page.goto(`${ORIGIN}/settings?section=notifications`);
		const subscribed = page.waitForResponse(
			(response) =>
				response.url().endsWith('/api/v1/push/subscriptions') &&
				response.request().method() === 'POST'
		);
		await page.getByRole('button', { name: 'Enable notifications' }).click();
		expect((await subscribed).status()).toBe(201);
		await expect(page.getByRole('button', { name: 'Disable notifications' })).toBeVisible();

		// Add a new episode and refresh: the backend sends a real push through FCM.
		feed.addEpisode();
		const refreshed = await page.evaluate<number>(
			async (podcastId) => {
				const response = await fetch(`/api/v1/podcasts/${podcastId}/refresh`, { method: 'POST' });
				return response.status;
			},
			podcast.id
		);
		expect(refreshed).toBe(200);

		// Wait for the browser service worker to receive the push and show the notification.
		let notification: BrowserNotification | null = null;
		for (let attempt = 0; attempt < 90; attempt += 1) {
			const notifications = await page.evaluate<BrowserNotification[]>(async () => {
				const registration = await navigator.serviceWorker.ready;
				const list = await registration.getNotifications();
				return list.map((item) => ({
					title: item.title,
					body: item.body,
					data: item.data
				}));
			});
			const match = notifications.find((item) => item.title === 'Real Push Show');
			if (match) {
				notification = match;
				break;
			}
			await page.waitForTimeout(1000);
		}
		expect(notification).not.toBeNull();
		if (!notification) throw new Error('No push notification received');
		expect(notification.title).toBe('Real Push Show');
		expect(notification.body).toMatch(/^New episode: Real Push Episode 3$/);
		expect(notification.data).toMatchObject({
			episode_id: expect.any(Number),
			url: expect.stringMatching(/^episodes\/\d+\?play=1$/)
		});

		const history = await page.evaluate<
			Array<{ kind: string; delivered: number; failed: number }>
		>(async () => {
			const response = await fetch('/api/v1/push/history');
			const body: unknown = await response.json();
			if (body && typeof body === 'object' && 'items' in body && Array.isArray(body.items)) {
				return body.items
					.filter((item: unknown): item is Record<string, unknown> =>
						Boolean(item) && typeof item === 'object'
					)
					.map((item) => ({
						kind: typeof item.kind === 'string' ? item.kind : '',
						delivered: typeof item.delivered === 'number' ? item.delivered : -1,
						failed: typeof item.failed === 'number' ? item.failed : -1
					}));
			}
			return [];
		});
		expect(
			history.some((item) => item.kind === 'new_episode' && item.delivered === 1 && item.failed === 0)
		).toBe(true);
	} finally {
		await context?.close();
		feed.server.close();
		rmSync(userDataDir, { recursive: true, force: true });
	}
});
