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

	test('setup, RSS subscribe, playback and position restore', async ({ page }) => {
	const feed = await startFeedServer();
	try {
		page.on('pageerror', (error) => console.log('PAGEERROR', error.message));
		page.on('console', (message) => {
			if (message.type() === 'error') console.log('CONSOLE_ERROR', message.text());
		});
		page.on('requestfailed', (request) =>
			console.log('REQUEST_FAILED', request.url(), request.failure()?.errorText)
		);
		await page.addInitScript(() => {
			try {
				localStorage.setItem('mion-locale', 'en');
			} catch {
				// ignore
			}
		});

		await page.goto('/');
		try {
			await expect(page.getByRole('heading', { name: 'Initial setup' })).toBeVisible();
		} catch (error) {
			console.log('DEBUG_URL', page.url());
			console.log('DEBUG_LOCALE', await page.evaluate(() => localStorage.getItem('mion-locale')));
			console.log('DEBUG_BODY', await page.locator('body').innerText());
			throw error;
		}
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
	} finally {
		feed.server.close();
	}
});
